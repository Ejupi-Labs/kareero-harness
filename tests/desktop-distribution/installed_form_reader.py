"""Private fresh AT-SPI snapshots, scoped to one original installed process."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import resource
import secrets
import select
import signal
import subprocess
import sys
import tempfile
import time

from installed_webkit_bridge import WebKitBridge

MAX_REPLY = 1024 * 1024
MAX_NODES = 2200
MAX_TEXT = 14000
MAX_DEPTH = 55
STATES = {"FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED",
          "CHECKED", "EDITABLE", "SELECTED", "EXPANDED", "COLLAPSED"}
FIELDS = {"name", "labelled_by", "role", "text", "states", "rect", "id", "parent", "depth"}
FORM_ROLES = ("entry", "text", "check box")
KEYBOARD_STATES = {"FOCUSED", "FOCUSABLE", "EDITABLE"}
BRIDGE_TAG = "webkit-filler"
BRIDGE_INTERACTIVE = KEYBOARD_STATES | {"ACTIVE", "DEFUNCT", "ENABLED", "SENSITIVE"}

DIAGNOSTIC_STAGES = {"first-fact-return-empty-reader", "first-fact-return-answers-reader"}
DIAGNOSTICS = {"identity", "session", "owner", "tree", "tree-forward", "tree-final", "bridge-forward", "bridge-final",
               "text", "label", "state", "rectangle", "row", "rows", "size", "duplicate", "unclassified",
               "decode", "timeout", "transport", "local-parent", "parent-absent", "parent-other",
               "parent-unavailable", "return-changed"}
FIRST_FACT_READER_FAILURES = {stage + "-" + diagnostic for stage in DIAGNOSTIC_STAGES for diagnostic in DIAGNOSTICS}

LIVE_OWNER_DIAGNOSTICS = {
    "owner-roots", "owner-family", "owner-app-family", "owner-app-proxy",
    "owner-desktop-app", "owner-web-app", "owner-crossing-absent",
    "owner-crossing-inventory", "owner-crossing-binding", "owner-frame-document",
    "owner-document-binding", "owner-local-transition", "owner-final-generation",
}
REVIEWED_DIAGNOSTICS = DIAGNOSTICS | LIVE_OWNER_DIAGNOSTICS | {
    "process-generation", "process-account", "handle-process", "handle-generation",
    "handle-bus", "handle-path", "handle-repeated", "role-missing", "reverse-position",
    "handle-serialized",
}
REVIEWED_READER_BOUNDARIES = frozenset(("reviewed-word-pre-tab", "reviewed-word-pre-return"))
REVIEWED_FOLDER_FAILURES = frozenset("reviewed-word-folder-" + detail
                                     for detail in ("status", "binding", "field", "literal-text"))
REVIEWED_READER_FAILURES = {
    boundary + "-" + detail
    for boundary in REVIEWED_READER_BOUNDARIES
    for detail in ("client", "foreground", "keyboard", "inventory", "disagreement", "cleanup",
                   *("reader-" + fault for fault in REVIEWED_DIAGNOSTICS))
}


def failure_message(error, *, reviewed=False):
    # Never serialize a native exception, its arguments, accessible names,
    # object IDs, or source text. Only this fixed diagnostic vocabulary leaves
    # a failed child's private file.
    if isinstance(error, ValueError) and len(error.args) == 1 and isinstance(error.args[0], str):
        name = error.args[0]
        if name.startswith("reader-") and name[7:] in (REVIEWED_DIAGNOSTICS if reviewed else DIAGNOSTICS):
            return ("reader-fault:" + name[7:]).encode("ascii")
    return b"reader-fault:unclassified"


def diagnostic_reason(window, category, payload):
    if category in REVIEWED_READER_BOUNDARIES:
        fault = next((name for name in REVIEWED_DIAGNOSTICS if payload == ("reader-fault:" + name).encode("ascii")),
                     "unclassified")
        return category + "-reader-" + fault
    stage = getattr(window, "_form_diagnostic", None)
    if stage not in DIAGNOSTIC_STAGES:
        return category + "-unavailable"
    for diagnostic in DIAGNOSTICS:
        if payload == ("reader-fault:" + diagnostic).encode("ascii"):
            return stage + "-" + diagnostic
    return stage + "-unclassified"


def tree_index(rows):
    """Validate the private identity graph independently of the row order."""
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_NODES:
        raise ValueError("reader-tree")
    index = {}
    for row in rows:
        if not isinstance(row, dict) or not {"id", "parent", "depth"} <= row.keys():
            raise ValueError("reader-tree")
        identity, parent, depth = row["id"], row["parent"], row["depth"]
        if (type(identity) is not int or not 0 <= identity < MAX_NODES or identity in index
                or parent is not None and (type(parent) is not int or not 0 <= parent < MAX_NODES)
                or type(depth) is not int or not 0 <= depth <= MAX_DEPTH):
            raise ValueError("reader-tree")
        index[identity] = row
    for row in rows:
        parent = row["parent"]
        if parent is None:
            if row["depth"] != 0:
                raise ValueError("reader-tree")
        elif parent not in index or index[parent]["depth"] != row["depth"] - 1:
            # Strictly decreasing depth on every parent link also excludes cycles.
            raise ValueError("reader-tree")
    return index


def decode_rows(raw, *, reviewed=False, live=False):
    if not raw or len(raw) > MAX_REPLY:
        raise ValueError("reader-size")
    def unique_keys(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError("reader-duplicate")
        return result

    reviewed = reviewed or live
    rows = json.loads(raw, object_pairs_hook=unique_keys)
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_NODES:
        raise ValueError("reader-rows")
    native_keys = set()
    bridge_row = None
    for row in rows:
        if not isinstance(row, dict) or set(row) != (FIELDS | {"native"} if reviewed else FIELDS):
            raise ValueError("reader-row")
        if any(not isinstance(row[key], str) or len(row[key]) > MAX_TEXT
               for key in ("role", "name", "labelled_by", "text")):
            raise ValueError("reader-text")
        if (not isinstance(row["states"], list) or any(not isinstance(s, str) or s not in STATES for s in row["states"])
                or len(row["states"]) != len(set(row["states"]))):
            raise ValueError("reader-state")
        rect = row["rect"]
        if rect is not None and (not isinstance(rect, list) or len(rect) != 4
                                 or any(type(value) is not int for value in rect)):
            raise ValueError("reader-rectangle")
        row["states"] = set(row["states"])
        if reviewed:
            handle = row["native"]
            if not isinstance(handle, list):
                raise ValueError("reader-handle-serialized")
            if live:
                if (len(handle) != 4 or type(handle[0]) is not int or handle[0] <= 1
                        or not isinstance(handle[1], str) or not re.fullmatch(r"[0-9]{1,24}", handle[1])
                        or any(not isinstance(token, str) or not re.fullmatch(r"[0-9a-f]{32}", token)
                               for token in handle[2:])):
                    raise ValueError("reader-handle-serialized")
            elif len(handle) == 8 and handle[4] == BRIDGE_TAG:
                if (bridge_row is not None or not inert_locator(handle[:4])
                        or type(handle[7]) is not int or handle[7] != 0
                        or any(not isinstance(anchor, list) or native_handle_fault(anchor) is not None
                               for anchor in handle[5:7])):
                    raise ValueError("reader-handle-serialized")
                bridge_row = row
                handle[5:7] = map(tuple, handle[5:7])
            elif native_handle_fault(handle) is not None:
                raise ValueError("reader-handle-serialized")
            row["native"] = tuple(handle)
            key = row["native"][2] if live else row["native"][:4]
            if key in native_keys:
                raise ValueError("reader-handle-repeated")
            native_keys.add(key)
    index = tree_index(rows)
    if bridge_row is not None:
        verify_bridge_wire(rows, index, bridge_row)
    return rows


def unique_bus(value):
    return isinstance(value, str) and len(value) <= 64 and re.fullmatch(r":[0-9]+\.[0-9]+", value) is not None


def bounded_locator(value):
    return isinstance(value, str) and re.fullmatch(r"[!-~]{1,64}", value) is not None


def native_handle_fault(handle, *, allow_inert=False):
    if len(handle) != 4:
        return "handle-serialized"
    pid, generation, bus, path = handle
    if type(pid) is not int or pid <= 1:
        return "handle-process"
    if not isinstance(generation, str) or not generation.isascii() or not generation.isdecimal():
        return "handle-generation"
    if not unique_bus(bus) and not (allow_inert and bounded_locator(bus)):
        return "handle-bus"
    if not isinstance(path, str) or len(path) > 512 or re.fullmatch(r"(?:/[A-Za-z0-9_]+)+", path) is None:
        return "handle-path"
    return None


def inert_locator(handle):
    return not unique_bus(handle[2]) and native_handle_fault(handle, allow_inert=True) is None


def verify_bridge_wire(rows, index, filler):
    identity = filler["native"]
    host = index.get(filler["parent"])
    panes = [row for row in rows if row["parent"] == filler["id"]]
    if (filler["role"] != "filler" or filler["states"] & BRIDGE_INTERACTIVE
            or host is None or host["role"] != "filler" or host["native"] != identity[5]
            or sum(row["parent"] == host["id"] for row in rows) != 1
            or len(panes) != 1 or panes[0]["role"] != "scroll pane" or panes[0]["native"] != identity[6]
            or filler["native"][:2] != panes[0]["native"][:2]
            or host["native"][0] == filler["native"][0]):
        raise ValueError("reader-handle-serialized")
    root = host
    while root["parent"] is not None:
        root = index[root["parent"]]
    if root["role"] != "application" or root["native"][:2] != host["native"][:2]:
        raise ValueError("reader-handle-serialized")


def valid_client(rect):
    return (isinstance(rect, (tuple, list)) and len(rect) == 4
            and all(type(value) is int and abs(value) <= 1_000_000 for value in rect)
            and rect[2] > 0 and rect[3] > 0)


def rectangle_contains(outer, inner):
    if not valid_client(outer) or not valid_client(inner):
        return False
    left, top, width, height = outer
    x, y, w, h = inner
    return left <= x and top <= y and x + w <= left + width and y + h <= top + height


def reviewed_word_snapshot(window, reason, *, session=None):
    from installed_desktop_window import input_command
    from installed_inbox_check import CheckFailure, require

    require(reason in REVIEWED_READER_BOUNDARIES, "reviewed-word-window")

    def observe(detail, read):
        try:
            return read()
        except (CheckFailure, ValueError, TypeError, OSError, subprocess.SubprocessError):
            raise CheckFailure(reason + "-" + detail) from None

    def subject():
        return window.process.pid, window.generation, window.window

    original = subject()

    def witness():
        observe("foreground", window.active)
        require(subject() == original, reason + "-foreground")
        pid, _, xid = original
        target = observe("foreground", lambda: int(xid, 16))
        focus = observe("keyboard", lambda: input_command("xdotool", "getwindowfocus",
                                                           reason=reason + "-keyboard").strip())
        require(focus.isascii() and focus.isdecimal() and int(focus) == target, reason + "-keyboard")
        listing = observe("inventory", lambda: input_command("wmctrl", "-lp", reason=reason + "-inventory"))
        owned_rows = [line.split(None, 4) for line in listing.splitlines()]
        owned_rows = [row for row in owned_rows if len(row) >= 3 and row[2] == str(pid)]
        require(len(owned_rows) == 1 and len(owned_rows[0]) == 5 and owned_rows[0][4] == "Kareero"
                and observe("inventory", lambda: int(owned_rows[0][0], 16)) == target, reason + "-inventory")
        client = observe("client", window.client)
        require(valid_client(client), reason + "-client")
        require(subject() == original, reason + "-foreground")
        return tuple(client)

    deadline = time.monotonic() + 15
    client = witness()
    if session is not None:
        def fresh():
            require(time.monotonic() < deadline, reason + "-reader-timeout")
            rows = session.request(reason, client, deadline)
            require(witness() == client, reason + "-client")
            require(time.monotonic() < deadline, reason + "-reader-timeout")
            return rows

        rows = fresh()
        if rows is None:
            rows = fresh()
            require(rows is not None and fresh() == rows, reason + "-disagreement")
        session.witness = witness
        return rows, client
    first = None
    deferred = False
    for attempt in range(3):
        require(time.monotonic() < deadline, reason + "-reader-timeout")
        try:
            rows = read_once(window, require, reason, reviewed_client=client,
                             deadline=deadline, defer=attempt == 0)
        except CheckFailure as failure:
            if str(failure) == "window-identity":
                raise CheckFailure(reason + "-foreground") from None
            if str(failure) in REVIEWED_READER_FAILURES and str(failure).startswith(reason + "-"):
                raise
            raise CheckFailure(reason + "-reader-unclassified") from None
        require(witness() == client, reason + "-client")
        require(time.monotonic() < deadline, reason + "-reader-timeout")
        if rows is None:
            require(attempt == 0, reason + "-reader-local-parent")
            deferred = True
        elif not deferred:
            return rows, client
        elif first is None:
            first = rows
        else:
            require(first == rows, reason + "-disagreement")
            return rows, client
        time.sleep(0.12)
        require(witness() == client, reason + "-client")
    raise CheckFailure(reason + "-disagreement")



class LiveReferences:
    """Strong native references, unique within this single reader connection."""

    def __init__(self):
        self.objects = []
        self.tokens = set()
        self.bridge = None
        self.applications = {}

    def reference(self, proxy, owner):
        if proxy is None or proxy != proxy:
            raise ValueError("reader-identity")
        matches = [(identity, token) for held, identity, token in self.objects if held == proxy]
        if len(matches) > 1 or matches and matches[0][0] != owner:
            raise ValueError("reader-identity")
        if matches:
            return matches[0][1]
        if len(self.objects) >= 2 * MAX_NODES + 4:
            raise ValueError("reader-size")
        token = secrets.token_hex(16)
        if token in self.tokens:
            raise ValueError("reader-identity")
        self.tokens.add(token)
        self.objects.append((proxy, owner, token))
        return token


LIVE_STEPS = ("reviewed-word-pre-tab", "reviewed-word-pre-return")


class ReviewedWordReader:
    def __init__(self, window):
        self.window = window
        self.subject = window.process.pid, window.generation, window.window
        self.child = None
        self.step = 0
        self.buffer = bytearray()
        self.initial = None
        self.settling = 0
        self.deadline = None
        self.category = LIVE_STEPS[0]

    def snapshot(self, reason):
        self.category = reason
        return reviewed_word_snapshot(self.window, reason, session=self)

    def remaining(self):
        delay = self.deadline - time.monotonic()
        if delay <= 0:
            raise subprocess.TimeoutExpired("reviewed reader", 0)
        return delay

    def recv(self):
        while b"\n" not in self.buffer:
            ready, _, _ = select.select([self.child.stdout], [], [], self.remaining())
            if not ready:
                raise subprocess.TimeoutExpired("reviewed reader", 0)
            chunk = os.read(self.child.stdout.fileno(), min(65536, MAX_REPLY + 1 - len(self.buffer)))
            if not chunk:
                raise ValueError("reader-transport")
            self.buffer.extend(chunk)
            if len(self.buffer) > MAX_REPLY:
                raise ValueError("reader-size")
        line, _, self.buffer = self.buffer.partition(b"\n")
        return bytes(line)

    def request(self, reason, client, deadline):
        from installed_inbox_check import require

        self.deadline = deadline
        require(self.step < len(LIVE_STEPS) and reason == LIVE_STEPS[self.step], reason + "-reader-transport")
        require((self.window.process.pid, self.window.generation, self.window.window) == self.subject,
                reason + "-foreground")
        try:
            if self.child is None:
                self.child = subprocess.Popen(
                    ["/usr/bin/python3", "-EsB", str(Path(__file__).resolve()),
                     str(self.subject[0]), self.subject[1], "reviewed-live", *map(str, client)],
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                    start_new_session=True, bufsize=0)
                self.client = client
            require(client == self.client, reason + "-client")
            require(self.child.poll() is None and not self.buffer, reason + "-reader-transport")
            self.remaining()
            challenge = secrets.token_hex(16)
            prefix = (reason + " " + challenge + " ").encode()
            self.child.stdin.write(prefix[:-1] + b"\n")
            reply = self.recv()
            if reply.startswith(b"reader-fault:"):
                require(False, diagnostic_reason(self.window, reason, reply))
            if not reply.startswith(prefix) or self.buffer:
                raise ValueError("reader-transport")
            payload = reply[len(prefix):]
            if payload == b"local-parent":
                require(not self.settling, reason + "-reader-local-parent")
                self.settling = 2
                return None
            rows = decode_rows(payload, live=True)
            verify_reviewed_document(rows, tree_index(rows), self.subject[0], client, live=True)
            stable = tuple((row["native"], row["id"], row["parent"], row["depth"], row["role"], row["name"],
                            row["labelled_by"], row["text"], row["states"] - {"FOCUSED", "SHOWING"}) for row in rows)
            # The consumer compares the reviewed content and controls after Tab.
            # Keep the entire forward identity graph fixed even outside that content.
            if self.initial is not None:
                require(stable == self.initial, reason + "-disagreement")
            self.initial = stable
            if self.settling:
                self.settling -= 1
            if not self.settling:
                self.step += 1
                if reason == LIVE_STEPS[1]:
                    self.receipt_rows = rows
            return rows
        except subprocess.TimeoutExpired:
            require(False, reason + "-reader-timeout")
        except ValueError as error:
            require(False, diagnostic_reason(self.window, reason, failure_message(error, reviewed=True)))
        except (OSError, subprocess.SubprocessError):
            require(False, reason + "-reader-transport")

    def before_tab(self):
        from installed_inbox_check import require

        reason = LIVE_STEPS[0]
        require(time.monotonic() < self.deadline, reason + "-reader-timeout")
        require(self.step == 1 and self.child.poll() is None and not self.buffer, reason + "-reader-transport")
        try:
            unsolicited, _, _ = select.select([self.child.stdout], [], [], 0)
        except (OSError, ValueError):
            require(False, reason + "-reader-transport")
        require(not unsolicited, reason + "-reader-transport")

    def finish(self):
        from installed_inbox_check import require

        reason = LIVE_STEPS[1]
        require(self.step == 2 and self.child is not None, reason + "-cleanup")
        try:
            self.child.stdin.close()
            ready, _, _ = select.select([self.child.stdout], [], [], self.remaining())
            if not ready:
                raise subprocess.TimeoutExpired("reviewed reader", 0)
            require(not os.read(self.child.stdout.fileno(), 1) and not self.buffer, reason + "-cleanup")
            require(self.child.wait(timeout=self.remaining()) == 0 and group_gone(self.child.pid),
                    reason + "-cleanup")
            require(self.witness() == self.client, reason + "-client")
            self.remaining()
            return self.deadline
        except subprocess.TimeoutExpired:
            require(False, reason + "-reader-timeout")
        except (OSError, subprocess.SubprocessError):
            require(False, reason + "-cleanup")


@contextmanager
def reviewed_word_session(window):
    from installed_inbox_check import require

    session = ReviewedWordReader(window)
    try:
        yield session
    finally:
        if session.child is not None:
            clean = retire(session.child)
            for stream in (session.child.stdin, session.child.stdout):
                if not stream.closed:
                    stream.close()
            require(clean, session.category + "-cleanup")

def group_gone(pid):
    try:
        os.killpg(pid, 0)
    except ProcessLookupError:
        return True
    return False


def retire(child):
    try:
        if child.poll() is None or not group_gone(child.pid):
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            child.wait(timeout=3)
        deadline = time.monotonic() + 2
        while not group_gone(child.pid) and time.monotonic() < deadline:
            time.sleep(0.05)
        return group_gone(child.pid)
    except (OSError, subprocess.SubprocessError):
        return False


HISTORY_DIAGNOSTIC = "manual-history"
HISTORY_CHILD_FAULTS = (
    "owner", "forward-parent", "forward-parent-opportunities", "forward-parent-packet",
    "forward-parent-versions", "forward-bridge", "label", "final-role", "final-parent",
    "final-child-count", "final-focus", "final-reciprocal", "final-root", "final-bridge",
)
HISTORY_FAULTS = (*HISTORY_CHILD_FAULTS, "transport", "timeout", "decode")
FAULT_PREFIX = b"reader-fault:"
HISTORY_CHILD_REPLIES = {FAULT_PREFIX + reason.encode("ascii"): reason for reason in HISTORY_CHILD_FAULTS}


class HistoryReaderFault(ValueError):
    """Fixed private diagnostic from the first failed native operation."""


def fresh_snapshot(window, require, category="form-reader"):
    stage = "first-fact-return-empty-reader"
    if getattr(window, "_form_diagnostic", None) != stage:
        return read_once(window, require, category)
    # This return has no input until both complete observations agree.
    # A single local parent change during the transition is never evidence.
    deadline = time.monotonic() + 15
    def subject():
        return window.process.pid, window.generation, window.window

    original = subject()
    first = None
    for attempt in range(3):
        require(subject() == original, stage + "-identity")
        require(time.monotonic() < deadline, stage + "-timeout")
        observed = read_once(window, require, category, deadline=deadline, defer=attempt == 0)
        require(subject() == original, stage + "-identity")
        require(time.monotonic() < deadline, stage + "-timeout")
        if observed is not None:
            if first is not None:
                require(first == observed, stage + "-return-changed")
                return observed
            first = observed
        time.sleep(0.12)
    require(False, stage + "-return-changed")


def read_once(window, require, category, *, deadline=None, defer=False, reviewed_client=None):
    window.active()
    stage = getattr(window, "_form_diagnostic", None)
    scoped = stage == HISTORY_DIAGNOSTIC
    first_fact = stage in DIAGNOSTIC_STAGES
    reviewed = reviewed_client is not None
    child = None
    retirement_failed = False
    failure = None
    rows = None

    def reason(detail):
        if reviewed or first_fact:
            return diagnostic_reason(window, category, FAULT_PREFIX + detail.encode("ascii"))
        return category + "-" + (detail if scoped else "unavailable")

    if reviewed and (scoped or first_fact):
        require(False, reason("unclassified"))

    try:
        with tempfile.TemporaryFile() as output:
            try:
                arguments = ["/usr/bin/python3", "-EsB", str(Path(__file__).resolve()),
                             str(window.process.pid), window.generation]
                if reviewed:
                    arguments.extend(["reviewed-word", *map(str, reviewed_client)])
                elif scoped:
                    arguments.append("--manual-history")
                elif first_fact:
                    arguments.append("--first-fact-reader")
                child = subprocess.Popen(arguments, stdout=output, stderr=subprocess.DEVNULL, start_new_session=True)
                timeout = 8 if deadline is None else max(0, min(8, deadline - time.monotonic()))
                status = child.wait(timeout=timeout)
                if status == 0:
                    output.seek(0)
                    payload = output.read(MAX_REPLY + 1)
                    try:
                        rows = decode_rows(payload, reviewed=reviewed)
                    except (ValueError, TypeError) as error:
                        if reviewed and error.args in (("reader-handle-serialized",), ("reader-handle-repeated",)):
                            failure = diagnostic_reason(window, category, failure_message(error, reviewed=True))
                        else:
                            failure = reason("unavailable" if scoped and payload.startswith(FAULT_PREFIX) else "decode")
                elif reviewed or first_fact:
                    output.seek(0)
                    payload = output.read(128)
                    if not (defer and status == 1 and payload == FAULT_PREFIX + b"local-parent"):
                        failure = diagnostic_reason(window, category, payload if reviewed or status == 1 else b"")
                else:
                    failure = category + "-unavailable"
                    if scoped and status == 1:
                        output.seek(0)
                        detail = HISTORY_CHILD_REPLIES.get(output.read(128))
                        if detail is not None:
                            failure = reason(detail)
            except subprocess.TimeoutExpired:
                failure = reason("timeout")
            except (OSError, subprocess.SubprocessError, ValueError, TypeError):
                failure = reason("transport")
            finally:
                if child is not None:
                    retirement_failed = not retire(child)
    except OSError:
        failure = reason("transport")
    finally:
        window.active()
    require(not retirement_failed, category + ("-cleanup" if category in REVIEWED_READER_BOUNDARIES else "-retirement"))
    require(failure is None, failure)
    return rows


@contextmanager
def form_observation(window, *, diagnostic=None):
    if diagnostic is not None and diagnostic not in DIAGNOSTIC_STAGES | {HISTORY_DIAGNOSTIC}:
        raise ValueError("reader-diagnostic")
    previous = getattr(window, "_form_observation", False)
    former_diagnostic = getattr(window, "_form_diagnostic", None)
    window._form_observation = True
    if diagnostic is not None:
        window._form_diagnostic = diagnostic
    try:
        yield
    finally:
        window._form_observation = previous
        window._form_diagnostic = former_diagnostic


def proc_identity(pid):
    path = Path("/proc") / str(pid)
    fields = (path / "stat").read_text().rsplit(")", 1)[1].split()
    return path.stat().st_uid, int(fields[1]), fields[19]


def owned(pid, owner):
    for _ in range(32):
        if pid <= 1:
            return False
        uid, parent, _ = proc_identity(pid)
        if uid != os.geteuid():
            return False
        if pid == owner:
            return True
        pid = parent
    return False


def original_process(pid, generation, *, reviewed=False):
    uid, _, actual = proc_identity(pid)
    if uid == 0 or uid != os.geteuid():
        raise ValueError("reader-process-account" if reviewed else "reader-identity")
    if actual != generation:
        raise ValueError("reader-process-generation" if reviewed else "reader-identity")
    # The observer inherits the same private graphical and accessibility bus.
    raw = (Path("/proc") / str(pid) / "environ").read_bytes()
    environment = dict(pair.split(b"=", 1) for pair in raw.split(b"\0") if b"=" in pair)
    for key in ("DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS"):
        value = os.environ.get(key)
        if not value or environment.get(key.encode()) != os.fsencode(value):
            raise ValueError("reader-session")


def verify_reviewed_document(rows, index, pid, client, *, live=False, passive_save=None):
    def parent_ids(row):
        while row["parent"] is not None:
            row = index[row["parent"]]
            yield row["id"]

    def application_binding(row):
        handle = row["native"]
        return (*handle[:2], handle[3]) if live else handle[:3]

    roots = [row for row in rows if row["parent"] is None]
    frames = [row for row in rows if row["role"] == "frame"]
    documents = [row for row in rows if row["role"] in ("document web", "document frame")]
    if len(roots) != 1 or len(frames) != 1 or len(documents) != 1:
        raise ValueError("reader-tree")
    root, frame, document = roots[0], frames[0], documents[0]
    if (root["role"] != "application" or root["native"][0] != pid
            or live and root["native"][2] != root["native"][3]
            or application_binding(frame) != application_binding(root)
            or frame["name"] != "Kareero" or root["id"] not in parent_ids(frame)
            or document["role"] != "document web" or frame["id"] not in parent_ids(document)
            or not {"VISIBLE", "SHOWING"} <= set(frame["states"]) or "VISIBLE" not in document["states"]):
        raise ValueError("reader-owner-frame-document" if live else "reader-owner")
    scrolled = "SHOWING" not in document["states"]
    if scrolled:
        if not live:
            raise ValueError("reader-owner")
        # The producer has already proved the exact reciprocal bridge. Check
        # its forward chain again within this live observation.
        ancestors = [index[key] for key in parent_ids(document)]
        if len(ancestors) < 4 or not {"VISIBLE", "ENABLED", "SENSITIVE", "FOCUSED", "FOCUSABLE"} <= set(document["states"]):
            raise ValueError("reader-owner-frame-document")
        pane, forward, host = ancestors[:3]
        if ((pane["role"], forward["role"], host["role"]) != ("scroll pane", "filler", "filler")
                or application_binding(pane) != application_binding(document)
                or application_binding(forward) != application_binding(document)
                or application_binding(host) != application_binding(root)
                or pane["native"][0] == pid):
            raise ValueError("reader-owner-frame-document")
    if any(application_binding(row) != application_binding(document) for row in rows
           if document["id"] in parent_ids(row)):
        raise ValueError("reader-owner-document-binding" if live else "reader-owner")

    if live and not valid_client(frame["rect"]):
        raise ValueError("reader-rectangle")
    x, y, width, height = client
    left, top, w, h = frame["rect"]
    # GTK can include native decorations around the X11 client area.
    if not all(-1 <= inset <= 96 for inset in (x - left, y - top,
                                               left + w - x - width, top + h - y - height)):
        raise ValueError("reader-rectangle")

    def overlaps_client(rect):
        if not valid_client(rect):
            return False
        left, top, w, h = rect
        return left < x + width and x < left + w and top < y + height and y < top + h

    focused = [row for row in rows if "FOCUSED" in row["states"]]
    leaf = max(focused, key=lambda row: row["depth"], default=None)
    if (leaf is None or document["id"] not in parent_ids(leaf)
            or not {row["id"] for row in focused if row is not leaf} <= set(parent_ids(leaf))):
        raise ValueError("reader-state")
    if scrolled:
        states = set(leaf["states"])
        if not {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"} <= states:
            if (not live or passive_save is None or {"ENABLED", "SENSITIVE", "EDITABLE"} & states
                    or not {"VISIBLE", "SHOWING", "FOCUSED", "FOCUSABLE"} <= states):
                raise ValueError("reader-state")
            passive_save(leaf)
        if (not rectangle_contains(frame["rect"], client) or not rectangle_contains(document["rect"], client)
                or document["rect"][1] >= y or not rectangle_contains(client, leaf["rect"])
                or not rectangle_contains(document["rect"], leaf["rect"])):
            raise ValueError("reader-rectangle")
    elif not overlaps_client(document["rect"]) or not overlaps_client(leaf["rect"]):
        raise ValueError("reader-rectangle")



def verify_live_embedding(rows, index, edge, owner):
    foreign = [row for row in rows if row["native"][0] != owner]
    if not edge:
        if foreign:
            raise ValueError("reader-owner-crossing-absent")
        return

    natives = {row["native"]: row for row in rows}
    host, forward, returned, pane = edge
    host_row, forward_row, pane_row = (natives.get(handle) for handle in (host, forward, pane))
    if (None in (host_row, forward_row, pane_row) or returned in natives
            or host_row["role"] != "filler" or forward_row["role"] != "filler"
            or pane_row["role"] != "scroll pane" or host[0] != owner or pane[0] == owner
            or forward_row["parent"] != host_row["id"] or pane_row["parent"] != forward_row["id"]
            or any((handle[:2], handle[3]) != (pane[:2], pane[3]) for handle in (forward, returned))):
        raise ValueError("reader-bridge-final")

    def within(row, ancestor):
        while row["parent"] is not None:
            row = index[row["parent"]]
            if row is ancestor:
                return True
        return False

    documents = [row for row in rows if row["role"] == "document web"]
    if len(documents) != 1 or not within(documents[0], pane_row):
        raise ValueError("reader-bridge-final")
    embedded = [row for row in rows if row in (forward_row, pane_row) or within(row, pane_row)]
    if foreign != embedded:
        raise ValueError("reader-owner-crossing-inventory")
    if any((row["native"][:2], row["native"][3]) != (pane[:2], pane[3]) for row in embedded):
        raise ValueError("reader-owner-crossing-binding")

def verify_passive_receipt_save(rows, receipt, save, leaf):
    from installed_capture_window import (REVIEWED_FOLDER, REVIEWED_RESULT, REVIEWED_SAVE, WORD_FILE_PENDING,
                                          receipt_descendants, reviewed_folder_receipt_carrier)
    from installed_inbox_check import CheckFailure

    binding_fault = "reviewed-word-folder-binding"
    status_fault = "reviewed-word-folder-status"
    try:
        if reviewed_folder_receipt_carrier(rows, binding_fault) is not receipt:
            raise ValueError(binding_fault)
    except CheckFailure as error:
        raise ValueError(binding_fault) from error
    if (save is not leaf or save["role"] not in ("button", "push button")
            or save["parent"] != receipt["id"] or save["native"][:2] != receipt["native"][:2]):
        raise ValueError(binding_fault)

    owned = receipt_descendants(rows, receipt)
    visible = [row for row in rows if "VISIBLE" in row["states"]]
    result_messages = WORD_FILE_PENDING | {REVIEWED_RESULT}
    status_roles = {"status", "status bar", "paragraph", "section-text", "text", "static", "section"}

    def has_exact_value(row, expected):
        values = {row["name"], row["text"]} - {""}
        if values == {expected}:
            return True
        if row["text"] != "\ufffc" or row["name"] not in ("", expected):
            return False
        direct = [child for child in rows if child["parent"] == row["id"]]
        return (len(direct) == 1 and direct[0]["role"] in {"paragraph", "text", "static", "section-text"}
                and direct[0]["native"][:2] == row["native"][:2]
                and "VISIBLE" in direct[0]["states"] and "EDITABLE" not in direct[0]["states"]
                and {direct[0]["name"], direct[0]["text"]} - {""} == {expected}
                and not any(child["parent"] == direct[0]["id"] for child in rows))

    messages = [(row, message) for row in visible if row["role"] in status_roles
                for message in result_messages if has_exact_value(row, message)]
    roots = [(row, message) for row, message in messages
             if not any(row in receipt_descendants(rows, ancestor)
                        for ancestor, _ in messages if ancestor is not row)]
    if (len(roots) != 1 or roots[0][0]["parent"] != receipt["id"]
            or any(row not in owned or row["native"][:2] != receipt["native"][:2]
                   or message != roots[0][1] for row, message in messages)
            or any(value.startswith(("Kareero could not confirm the export.",
                                      "The reviewed Word files changed", "The files may already exist."))
                   for row in visible for value in (row["name"], row["text"]))
            or any(row["role"] in status_roles and
                   (({row["name"], row["text"]} & result_messages)
                    or (row["parent"] == receipt["id"] and (row["name"] or row["text"])))
                   and not any(candidate is row for candidate, _ in messages) for row in visible)):
        raise ValueError(status_fault)
    pending = roots[0][1] in WORD_FILE_PENDING
    expected = REVIEWED_SAVE if pending else "Word files saved"
    if (save["name"] != expected or not has_exact_value(save, expected)
            or any(row is not save and row["role"] in ("button", "push button")
                   and ({row["name"], row["text"]} & {REVIEWED_SAVE, "Word files saved"}) for row in visible)):
        raise ValueError(binding_fault)
    if pending and any({row["name"], row["text"]} & {REVIEWED_FOLDER, "Copy folder path"} for row in visible):
        raise ValueError(status_fault)


def read_form(pid, generation, *, reviewed_client=None, references=None, receipt_scope=None,
              receipt_identity=None, receipt_save_path=None, history_diagnostic=False):
    import pyatspi as at
    from gi.repository import GLib

    errors = (GLib.Error, RuntimeError, AttributeError, NotImplementedError, ValueError, OSError)

    @contextmanager
    def operation(reason):
        try:
            yield
        except HistoryReaderFault:
            raise
        except errors:
            if history_diagnostic:
                raise HistoryReaderFault(reason) from None
            raise

    def reject(reason):
        if history_diagnostic:
            raise HistoryReaderFault(reason)
        raise ValueError("reader-tree-forward" if reason.startswith("forward-") else "reader-tree-final")

    reviewed = reviewed_client is not None

    if reviewed and history_diagnostic:
        raise ValueError("reader-tree")

    def check_original_process():
        if reviewed:
            original_process(pid, generation, reviewed=True)
        else:
            original_process(pid, generation)

    with operation("owner"):
        check_original_process()
    if reviewed and not valid_client(reviewed_client):
        raise ValueError("reader-rectangle")
    records = []
    observed = {}
    native_keys = set()
    bridge_candidate = None
    tree_nodes = {}
    bridge = WebKitBridge(pid, at)
    links = []
    form_rows = []
    visited = 0
    area = ""
    cues = {"Opportunities": "-opportunities", "Application packet": "-packet", "Saved versions": "-versions"}

    scoped_nodes = {}
    receipt_path, anchored = receipt_scope if receipt_scope is not None else ((), {})
    scope_prefixes = {path[:length] for path in anchored for length in range(1, len(path) + 1)}
    if receipt_save_path is not None and (
            not reviewed or references is None or receipt_identity is None or receipt_scope is None
            or receipt_path not in anchored or receipt_save_path[:-1] != receipt_path
            or receipt_save_path not in anchored or anchored[receipt_save_path][1] not in ("button", "push button")
            or anchored[receipt_save_path][:1] != anchored[receipt_path][:1]):
        raise ValueError("reviewed-word-folder-binding")

    def owner_error(detail):
        return ValueError("reader-owner-" + detail if references is not None else "reader-owner")

    def check_node(node, *, owner_detail="family"):
        with operation("owner"):
            node_pid = reviewed_value(node.get_process_id, "handle-process") if reviewed else node.get_process_id()
            if reviewed and (type(node_pid) is not int or node_pid <= 1):
                raise ValueError("reader-handle-process")
            if node_pid not in observed:
                if not owned(node_pid, pid):
                    raise owner_error(owner_detail)
                observed[node_pid] = proc_identity(node_pid)

    def reviewed_value(read, fault):
        try:
            return read()
        except errors:
            raise ValueError("reader-" + fault) from None

    def native_handle(node, *, allow_inert=False):
        owner = reviewed_value(node.get_process_id, "handle-process")
        if type(owner) is not int or owner <= 1 or owner not in observed:
            raise ValueError("reader-handle-process")
        generation = observed[owner][2]
        if not isinstance(generation, str) or not generation.isascii() or not generation.isdecimal():
            raise ValueError("reader-handle-generation")
        if references is not None:
            app = reviewed_value(node.get_application, "identity")
            if app is None:
                raise ValueError("reader-identity")
            check_node(app, owner_detail="app-family")
            app_pid = reviewed_value(app.get_process_id, "handle-process")
            reviewed_value(app.clear_cache, "identity")
            if (reviewed_value(app.getRoleName, "role-missing") != "application"
                    or reviewed_value(app.get_process_id, "handle-process") != app_pid
                    or reviewed_value(app.getState, "state").contains(at.STATE_DEFUNCT)):
                raise owner_error("app-proxy")
            if owner == pid:
                if app != roots[0] or app_pid != pid:
                    raise owner_error("desktop-app")
            elif app != roots[0]:
                if app_pid != owner or reviewed_value(app.get_application, "identity") != app:
                    raise owner_error("web-app")
            app_token = references.reference(app, observed[app_pid])
            token = references.reference(node, observed[owner])
            if references.applications.setdefault(token, app_token) != app_token:
                raise ValueError("reader-identity")
            return owner, generation, token, app_token
        bus = reviewed_value(lambda: node.app.bus_name, "handle-bus")
        if not unique_bus(bus) and not (allow_inert and bounded_locator(bus)):
            raise ValueError("reader-handle-bus")
        path = reviewed_value(lambda: node.path, "handle-path")
        handle = (owner, generation, bus, path)
        fault = native_handle_fault(handle, allow_inert=allow_inert)
        if fault is not None:
            raise ValueError("reader-" + fault)
        return handle

    def normalize(value):
        value = " ".join((value or "").split())
        if len(value) > MAX_TEXT:
            raise ValueError("reader-text")
        return value

    def text(node, required=False):
        try:
            content = node.queryText()
            count = content.characterCount
        except errors as error:
            if required or reviewed and not isinstance(error, NotImplementedError):
                raise
            return ""
        if (reviewed and type(count) is not int) or not 0 <= count <= MAX_TEXT:
            raise ValueError("reader-text")
        try:
            value = content.getText(0, count)
        except errors:
            if required or reviewed:
                raise
            return ""
        if required or reviewed:
            if not isinstance(value, str) or len(value) != count:
                raise ValueError("reader-text")
            return value if required else normalize(value)
        return normalize(value)

    def complete_text(role, states):
        return "EDITABLE" in states or reviewed and role in ("entry", "text") and "FOCUSABLE" in states

    def flags(node):
        state = node.getState()
        if reviewed and (state is None or state.contains(at.STATE_DEFUNCT)):
            raise ValueError("reader-state")
        return sorted(flag for flag in STATES if state.contains(getattr(at, "STATE_" + flag)))

    def form_control(role, states):
        return role in FORM_ROLES and ("EDITABLE" in states or role == "check box" or "FOCUSABLE" in states)

    def relation_text(node, control, seen, depth=0):
        check_node(node)
        if node == control or node in seen or node not in tree_nodes:
            return ""
        seen.append(node)
        node.clear_cache()
        if depth > 3 or node.childCount > 16:
            raise ValueError("reader-label")
        states = flags(node)
        if "VISIBLE" not in states or "EDITABLE" in states or form_control(node.getRoleName(), states):
            return ""
        # A target can represent its caption through its name, its text, and
        # its children. Only agree on one full caption, retaining the ordered
        # contents of distinct children, including any repeated words.
        children = []
        for index in range(node.childCount):
            caption = relation_text(node.getChildAtIndex(index), control, seen, depth + 1)
            if not caption:
                return ""
            children.append(caption)
        values = [value for value in (normalize(node.name), text(node),
                                      normalize(" ".join(children))) if value]
        if not values or any(value != values[0] for value in values):
            return ""
        return values[0]

    def label(node):
        targets = []
        for relation in node.getRelationSet():
            if relation.getRelationType() != at.RELATION_LABELLED_BY:
                continue
            if not 0 <= relation.getNTargets() <= 12:
                raise ValueError("reader-label")
            for index in range(relation.getNTargets()):
                targets.append(relation.getTarget(index))
        if len(targets) != 1:
            return ""
        return relation_text(targets[0], node, [])

    def geometry(node, required=False):
        try:
            extents = node.queryComponent().getExtents(at.DESKTOP_COORDS)
            rect = [extents.x, extents.y, extents.width, extents.height]
        except errors as error:
            if required or reviewed and not isinstance(error, NotImplementedError):
                raise
            return None
        if reviewed and (any(type(value) is not int for value in rect)
                         or required and not valid_client(rect)):
            raise ValueError("reader-rectangle")
        return rect

    def walk(node, parent, position, depth, path=()):
        nonlocal bridge_candidate, visited, area
        visited += 1
        if node is None or visited > MAX_NODES or depth > MAX_DEPTH:
            raise ValueError("reader-tree")
        check_node(node)
        if node in tree_nodes:
            raise ValueError("reader-tree")
        # Even a new observer can see cached properties from a replaced editor.
        # Refresh the owned object before reading focus, relationships or form evidence.
        node.clear_cache()
        with operation("forward-parent" + area):
            native_parent = node.get_parent()
            if parent is None:
                if native_parent is not None and native_parent != desktop:
                    reject("forward-parent" + area)
                parent_changed = False
            else:
                parent_changed = native_parent != parent
        if parent_changed:
            if history_diagnostic:
                reason = ("forward-parent" + area if native_parent is None or bridge.edge is not None or position != 0
                          else "forward-bridge")
                with operation(reason):
                    bridge.observe(node, parent, native_parent, position)
            else:
                if native_parent is None:
                    raise ValueError("reader-parent-absent")
                if node.getRoleName() != "scroll pane":
                    # Never borrow a second parent. Identify an owned local change
                    # only to let a new observer read the entire settled view.
                    process = node.get_process_id()
                    if (process == pid or parent.get_process_id() != process
                            or native_parent.get_process_id() != process):
                        raise ValueError("reader-parent-other")
                    if native_parent == node or node.getRoleName() in ("application", "frame", "filler", "document web"):
                        raise ValueError("reader-parent-unavailable")
                    check_node(native_parent)
                    native_parent.clear_cache()
                    application = node.get_application()
                    if application is None or any(obj.get_application() != application for obj in (parent, native_parent)):
                        raise ValueError("reader-parent-other")
                    if any(obj.getState().contains(at.STATE_DEFUNCT) for obj in (node, parent, native_parent)):
                        raise ValueError("reader-parent-unavailable")
                    if proc_identity(process) != observed[process] or not owned(process, pid):
                        raise owner_error("local-transition")
                    check_original_process()
                    raise ValueError("reader-local-parent")
                try:
                    bridge.observe(node, parent, native_parent, position)
                except errors:
                    raise ValueError("reader-bridge-forward") from None
        role = native_role = node.getRoleName()
        states = flags(node)
        name = normalize(node.name)
        form_field = form_control(role, states)
        child_count = node.childCount
        if not 0 <= child_count <= MAX_NODES:
            raise ValueError("reader-tree")
        required_geometry = (reviewed and (native_role in ("frame", "document web")
                                           or {"FOCUSED", "FOCUSABLE"} <= set(states)))
        rect = geometry(node, required=required_geometry or form_field and "FOCUSED" in states)
        if role == "section" and child_count == 0:
            role = "section-text"
        record = dict(id=len(records), parent=None if parent is None else tree_nodes[parent], depth=depth,
                      name=name, labelled_by="", role=role,
                      text=text(node, required=complete_text(role, states)), states=states, rect=rect)
        if receipt_scope is not None:
            scoped_nodes[path] = node
            if path in anchored:
                owner_prefix, expected_role, expected_name, expected_text = anchored[path]
                node_pid = node.get_process_id()
                if ((node_pid, observed[node_pid][2]) != owner_prefix
                        or role != expected_role
                        or expected_name is not None and name != expected_name
                        or expected_text is not None and record["text"] != expected_text):
                    raise ValueError("reader-tree-final")
        if reviewed:
            inert = (native_role == "filler" and parent is not None and position == 0
                     and child_count == 1 and not BRIDGE_INTERACTIVE.intersection(states))
            key = native_handle(node, allow_inert=inert)
            if references is None and inert_locator(key):
                if bridge_candidate is not None:
                    raise ValueError("reader-handle-bus")
                bridge_candidate = (node, record)
            if key in native_keys:
                raise ValueError("reader-handle-repeated")
            if not native_role:
                raise ValueError("reader-role-missing")
            if parent is not None and reviewed_value(node.get_index_in_parent, "reverse-position") != position:
                raise ValueError("reader-reverse-position")
            native_keys.add(key)
            record["native"] = key
        records.append(record)
        if history_diagnostic and role == "heading" and "VISIBLE" in states:
            area = cues.get(name, cues.get(record["text"], area))
        tree_nodes[node] = record["id"]
        links.append((node, native_parent, parent, position, child_count, native_role, record))
        if form_field:
            form_rows.append((node, record))
        for index in range(child_count):
            child_path = (*path, index)
            if (receipt_scope is None or child_path in scope_prefixes
                    or child_path[:len(receipt_path)] == receipt_path):
                walk(node.getChildAtIndex(index), node, index, depth + 1, child_path)

    desktop = at.Registry.getDesktop(0)
    def owned_roots():
        desktop.clear_cache()
        roots = []
        count = desktop.childCount
        if not 0 <= count <= MAX_NODES:
            raise ValueError("reader-tree")
        for index in range(count):
            root = desktop.getChildAtIndex(index)
            if root is None:
                raise ValueError("reader-tree")
            if owned(root.get_process_id(), pid):
                roots.append(root)
        return roots

    roots = owned_roots()
    if reviewed and len(roots) != 1:
        raise owner_error("roots")
    try:
        for index, root in enumerate(roots):
            walk(root, None, index, 0, (index,))
    except ValueError as error:
        if error.args == ("reader-tree",):
            raise ValueError("reader-tree-forward") from None
        raise
    if receipt_scope is not None and not anchored.keys() <= scoped_nodes.keys():
        raise ValueError("reader-tree-final")
    if receipt_identity is not None:
        identities = {path: records[tree_nodes[scoped_nodes[path]]]["native"] for path in anchored}
        if receipt_identity and receipt_identity != identities:
            raise ValueError("reader-identity")
        receipt_identity.update(identities)
    for node, record in form_rows:
        check_node(node)
        node.clear_cache()
        if (node.getRoleName() == record["role"]
                and flags(node) == record["states"] and normalize(node.name) == record["name"]
                and text(node, required=complete_text(record["role"], record["states"])) == record["text"]):
            with operation("label"):
                record["labelled_by"] = label(node)
    # Revalidate the actual objects and links without a second recursive tree
    # traversal. Looking at every current focus state also detects a previously
    # unfocused object acquiring the keyboard while the labels were read.
    for node, native_parent, parent, position, child_count, native_role, record in links:
        check_node(node)
        node.clear_cache()
        with operation("final-focus"):
            current_states = flags(node)
        with operation("final-role"):
            current_role = node.getRoleName()
            if reviewed and not current_role:
                raise ValueError("reader-role-missing")
            if current_role != native_role:
                reject("final-role")
        with operation("final-parent"):
            if node.get_parent() != native_parent:
                reject("final-parent")
        with operation("final-child-count"):
            if node.childCount != child_count:
                reject("final-child-count")
        if set(current_states) & KEYBOARD_STATES != set(record["states"]) & KEYBOARD_STATES:
            reject("final-focus")
        with operation("final-reciprocal"):
            if parent is not None and parent.getChildAtIndex(position) != node:
                reject("final-reciprocal")
        if reviewed:
            states = set(current_states)
            required_geometry = native_role in ("frame", "document web") or {"FOCUSED", "FOCUSABLE"} <= states
            inert = bridge_candidate is not None and node is bridge_candidate[0]
            if (current_states != record["states"] or native_handle(node, allow_inert=inert) != record["native"]
                    or normalize(node.name) != record["name"] or text(node, required=complete_text(native_role, states)) != record["text"]
                    or geometry(node, required=required_geometry) != record["rect"]):
                raise ValueError("reader-tree-final")
            if parent is not None and reviewed_value(node.get_index_in_parent, "reverse-position") != position:
                raise ValueError("reader-reverse-position")
        if (receipt_save_path is not None and node == scoped_nodes[receipt_save_path]
                and "FOCUSED" in current_states and not {"ENABLED", "SENSITIVE"} & set(current_states)
                and any(relation.getRelationType() == at.RELATION_LABELLED_BY
                        for relation in node.getRelationSet())):
            raise ValueError("reviewed-word-folder-binding")
        if record["labelled_by"]:
            with operation("label"):
                if (current_states != record["states"] or normalize(node.name) != record["name"]
                        or text(node, required=complete_text(record["role"], current_states)) != record["text"]
                        or label(node) != record["labelled_by"]):
                    reject("label")
    with operation("final-bridge"):
        try:
            bridge.verify(tree_nodes)
        except errors:
            raise ValueError("reader-bridge-final") from None
    if references is not None:
        edge = tuple(native_handle(obj) for obj in bridge.edge) if bridge.edge is not None else ()
        verify_live_embedding(records, tree_index(records), edge, pid)
        if references.bridge is not None and edge != references.bridge:
            raise ValueError("reader-bridge-final")
        references.bridge = edge
    if bridge_candidate is not None:
        node, record = bridge_candidate
        if bridge.edge is None or bridge.edge[1] is not node:
            raise ValueError("reader-handle-bus")
        host, _, _, pane = bridge.edge
        anchors = tuple(records[tree_nodes[anchor]]["native"] for anchor in (host, pane))
        if (native_handle(node, allow_inert=True) != record["native"]
                or any(native_handle(anchor) != key for anchor, key in zip((host, pane), anchors))):
            raise ValueError("reader-tree-final")
        record["native"] += (BRIDGE_TAG, *anchors, 0)
    with operation("final-root"):
        if roots != owned_roots():
            reject("final-root")
    index = tree_index(records)
    if reviewed:
        if references is None:
            verify_reviewed_document(records, index, pid, reviewed_client)
        else:
            def passive_save(leaf):
                receipt_node = scoped_nodes[receipt_path]
                save_node = scoped_nodes[receipt_save_path]
                verify_passive_receipt_save(records, records[tree_nodes[receipt_node]],
                                            records[tree_nodes[save_node]], leaf)

            verify_reviewed_document(records, index, pid, reviewed_client, live=True,
                                     passive_save=passive_save if receipt_save_path is not None else None)
    with operation("owner"):
        for node_pid, identity in observed.items():
            if proc_identity(node_pid) != identity or not owned(node_pid, pid):
                raise owner_error("final-generation")
        check_original_process()
    return records



def serve_reviewed_word(pid, generation, client):
    references = LiveReferences()
    try:
        def observe(step, allow_transient=False):
            prefix = (step + " ").encode()
            request = sys.stdin.buffer.readline(len(prefix) + 34)
            if not re.fullmatch(re.escape(prefix) + rb"[0-9a-f]{32}\n", request):
                raise ValueError("reader-transport")
            try:
                rows = read_form(pid, generation, reviewed_client=client, references=references)
            except ValueError as error:
                if not allow_transient or error.args != ("reader-local-parent",):
                    raise
                payload = b"local-parent"
            else:
                payload = json.dumps(rows, ensure_ascii=False).encode()
                decode_rows(payload, live=True)
            reply = request[:-1] + b" " + payload + b"\n"
            if len(reply) > MAX_REPLY:
                raise ValueError("reader-size")
            sys.stdout.buffer.write(reply)
            sys.stdout.buffer.flush()
            return payload == b"local-parent"

        for step in LIVE_STEPS:
            if observe(step, allow_transient=True):
                observe(step)
                observe(step)
        if sys.stdin.buffer.read(1):
            raise ValueError("reader-transport")
        return 0
    except Exception as error:
        sys.stdout.buffer.write(failure_message(error, reviewed=True) + b"\n")
        return 1

def folder_receipt_read(window, viewport, plan, other, original, deadline):
    from installed_inbox_check import require

    reason = "reviewed-word-folder"
    window.active()
    child = None
    data = json.dumps({
        "plan": plan,
        "other": {field: getattr(other, field) for field in ("posting_id", "url", "receipt_id", "operation_id", "digest")},
        "operation": original.packet_operation,
        "deadline": deadline,
    }, ensure_ascii=True).encode("ascii")
    require(len(data) <= MAX_REPLY and time.monotonic() < deadline, reason)
    try:
        with tempfile.TemporaryFile() as instructions, tempfile.TemporaryFile() as output:
            instructions.write(data)
            instructions.seek(0)
            child = subprocess.Popen(
                ["/usr/bin/python3", "-EsB", str(Path(__file__).resolve()), str(window.process.pid),
                 window.generation, "reviewed-folder", *map(str, viewport)],
                stdin=instructions, stdout=output, stderr=subprocess.DEVNULL, start_new_session=True,
            )
            remaining = deadline - time.monotonic()
            require(remaining > 0, reason)
            status = child.wait(timeout=remaining)
            require(group_gone(child.pid) and time.monotonic() < deadline, reason)
            output.seek(0)
            payload = output.read(MAX_REPLY + 1)
            require(len(payload) <= MAX_REPLY, reason)
            if status == 1:
                reason_by_payload = {name.encode("ascii"): name for name in REVIEWED_FOLDER_FAILURES}
                require(False, reason_by_payload.get(payload, reason))
            require(status == 0, reason)
            value = json.loads(payload)
    except (OSError, ValueError, subprocess.SubprocessError):
        require(False, reason)
    finally:
        if child is not None:
            require(retire(child), reason)
    window.active()
    require(time.monotonic() < deadline, reason)
    return value


def serve_reviewed_folder(pid, generation, client):
    from types import SimpleNamespace
    import pyatspi as at
    from installed_capture_window import REVIEWED_FOLDER, reviewed_folder_receipt_projection
    from installed_desktop_window import text_values

    request = json.loads(sys.stdin.buffer.read(MAX_REPLY + 1))
    receipt_path, anchored, save_path = request["plan"]
    scope = (tuple(receipt_path), {
        tuple(path): (tuple(owner), role, name, text) for path, (owner, role, name, text) in anchored
    })
    other = SimpleNamespace(**request["other"])
    original = SimpleNamespace(packet_operation=request["operation"])
    deadline = request["deadline"]
    references = LiveReferences()
    identities = {}

    def live_node(row, reason="reader-identity"):
        matches = [(node, owner) for node, owner, token in references.objects
                   if token == row["native"][2] and owner[2] == row["native"][1]]
        if len(matches) != 1 or matches[0][0].get_process_id() != row["native"][0]:
            raise ValueError(reason)
        return matches[0]

    def current_owner(node, row, owner):
        process = node.get_process_id()
        return process == row["native"][0] and proc_identity(process) == owner

    def check_caption_child(child, heading, field, heading_row, children):
        if len(children) != 1:
            raise ValueError("reviewed-word-folder-field")
        row, = children
        if (row["native"][:2] != heading_row["native"][:2]
                or row["native"][3] != heading_row["native"][3]
                or row["depth"] != heading_row["depth"] + 1
                or row["role"] != "label" or row["text"] != REVIEWED_FOLDER
                or row["name"] not in ("", REVIEWED_FOLDER)
                or not {"VISIBLE", "SHOWING"} <= row["states"]
                or KEYBOARD_STATES & row["states"]):
            raise ValueError("reviewed-word-folder-field")
        held, owner = live_node(row, "reviewed-word-folder-field")
        if child != held or not current_owner(held, row, owner):
            raise ValueError("reviewed-word-folder-field")
        held.clear_cache()
        state = held.getState()
        if (held.getRoleName() != "label" or held.get_parent() != heading
                or heading.childCount != 1 or held.get_index_in_parent() != 0
                or heading.getChildAtIndex(0) != held
                or not all(state.contains(flag) for flag in (at.STATE_VISIBLE, at.STATE_SHOWING))
                or state.contains(at.STATE_DEFUNCT)
                or any(state.contains(getattr(at, "STATE_" + flag)) for flag in KEYBOARD_STATES)
                or held.name not in (None, "", REVIEWED_FOLDER)):
            raise ValueError("reviewed-word-folder-field")
        reverse = [item for item in held.getRelationSet() if item.getRelationType() == at.RELATION_LABEL_FOR]
        if len(reverse) > 1 or reverse and (reverse[0].getNTargets() != 1 or reverse[0].getTarget(0) != field):
            raise ValueError("reviewed-word-folder-field")
        caption = held.queryText()
        count = caption.characterCount
        if (type(count) is not int or count != len(REVIEWED_FOLDER)
                or caption.getText(0, count) != REVIEWED_FOLDER or caption.characterCount != count
                or not current_owner(held, row, owner)):
            raise ValueError("reviewed-word-folder-field")

    while time.monotonic() < deadline:
        rows = read_form(pid, generation, reviewed_client=client, references=references,
                         receipt_scope=scope, receipt_identity=identities, receipt_save_path=tuple(save_path))
        rows = decode_rows(json.dumps(rows, ensure_ascii=False).encode(), live=True)
        field = reviewed_folder_receipt_projection(rows, client, other, original)
        if field is None:
            # Only the verified original pending state can cause a scoped re-observation.
            time.sleep(min(.08, max(0, deadline - time.monotonic())))
            continue
        label, = (row for row in rows if row["role"] == "heading"
                  and REVIEWED_FOLDER in text_values(row) and "VISIBLE" in row["states"])
        node, node_owner = live_node(field)
        target, target_owner = live_node(label)
        children = [row for row in rows if row["parent"] == label["id"]]
        parent = node.get_parent()
        bound_label = None
        for _ in range(2):
            node.clear_cache()
            target.clear_cache()
            relations = [item for item in node.getRelationSet() if item.getRelationType() == at.RELATION_LABELLED_BY]
            field_state = node.getState()
            label_state = target.getState()
            field_index, label_index = node.get_index_in_parent(), target.get_index_in_parent()
            if (time.monotonic() >= deadline or parent is None
                    or node.get_parent() != parent or target.get_parent() != parent
                    or label_index < 0 or field_index != label_index + 1
                    or parent.getChildAtIndex(label_index) != target or parent.getChildAtIndex(field_index) != node
                    or node.getRoleName() != field["role"] or target.getRoleName() != "heading"
                    or len(relations) != 1 or relations[0].getNTargets() != 1
                    or field_state.contains(at.STATE_EDITABLE)
                    or not all(field_state.contains(flag) for flag in
                               (at.STATE_VISIBLE, at.STATE_SHOWING, at.STATE_FOCUSABLE,
                                at.STATE_ENABLED, at.STATE_SENSITIVE))
                    or not all(label_state.contains(flag) for flag in (at.STATE_VISIBLE, at.STATE_SHOWING))
                    or not current_owner(node, field, node_owner)
                    or not current_owner(target, label, target_owner)):
                raise ValueError("reviewed-word-folder-field")
            live_label = relations[0].getTarget(0)
            if live_label is None or bound_label is not None and live_label != bound_label:
                raise ValueError("reviewed-word-folder-field")
            if live_label != target:
                check_caption_child(live_label, target, node, label, children)
            bound_label = live_label
            if time.monotonic() >= deadline:
                raise ValueError("reviewed-word-folder-field")
            interface = node.queryText()
            count = interface.characterCount
            if (type(count) is not int or count != len(field["text"]) or not 0 < count <= 1024
                    or interface.getText(0, count) != field["text"] or interface.characterCount != count):
                raise ValueError("reviewed-word-folder-literal-text")
        original_process(pid, generation, reviewed=True)
        if time.monotonic() >= deadline:
            raise ValueError("reader-timeout")
        sys.stdout.buffer.write(json.dumps(field["text"], ensure_ascii=True).encode("ascii"))
        return 0
    raise ValueError("reader-timeout")


def main():
    # An unlinked private file is the only output channel; the child also
    # enforces the maximum size before writing or emitting anything.
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_REPLY, MAX_REPLY))
    arguments = sys.argv[1:]
    if len(arguments) not in (2, 3, 7) or not all(value.isascii() and value.isdecimal() for value in arguments[:2]):
        return 1
    scoped = arguments[2:] == ["--manual-history"]
    first_fact = arguments[2:] == ["--first-fact-reader"]
    if len(arguments) == 3 and not (scoped or first_fact):
        return 1
    client = None
    if len(arguments) == 7:
        if arguments[2] not in ("reviewed-word", "reviewed-live", "reviewed-folder") or not all(
                re.fullmatch(r"-?[0-9]{1,7}", value) for value in arguments[3:]):
            return 1
        client = tuple(map(int, arguments[3:]))
        if not valid_client(client):
            return 1
    pid, generation = int(arguments[0]), arguments[1]
    if client is not None and arguments[2] == "reviewed-live":
        return serve_reviewed_word(pid, generation, client)
    try:
        if client is not None and arguments[2] == "reviewed-folder":
            try:
                return serve_reviewed_folder(pid, generation, client)
            except Exception as error:
                reason = error.args[0] if len(error.args) == 1 and isinstance(error.args[0], str) else None
                if reason in REVIEWED_FOLDER_FAILURES:
                    sys.stdout.buffer.write(reason.encode("ascii"))
                    return 1
                raise
        options = {}
        if scoped:
            options["history_diagnostic"] = True
        elif client is not None:
            options["reviewed_client"] = client
        payload = json.dumps(read_form(pid, generation, **options), ensure_ascii=False).encode()
        if len(payload) > MAX_REPLY:
            raise ValueError("reader-size")
        decode_rows(payload, reviewed=client is not None)
        sys.stdout.buffer.write(payload)
        return 0
    except HistoryReaderFault as failed:
        if scoped and len(failed.args) == 1 and failed.args[0] in HISTORY_CHILD_FAULTS:
            sys.stdout.buffer.write(FAULT_PREFIX + failed.args[0].encode("ascii"))
        return 1
    except Exception as error:
        if first_fact or client is not None:
            sys.stdout.buffer.write(failure_message(error, reviewed=client is not None))
        return 1


if __name__ == "__main__":
    sys.exit(main())
