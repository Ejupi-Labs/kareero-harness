"""Private fresh AT-SPI snapshots, scoped to one original installed process."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import resource
import signal
import subprocess
import sys
import tempfile
import time

MAX_REPLY = 1024 * 1024
MAX_NODES = 2200
MAX_TEXT = 14000
STATES = {"FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED",
          "CHECKED", "EDITABLE", "SELECTED", "EXPANDED", "COLLAPSED"}
FIELDS = {"name", "labelled_by", "role", "text", "states", "rect"}
FORM_ROLES = ("entry", "text", "check box")


def decode_rows(raw):
    if not raw or len(raw) > MAX_REPLY:
        raise ValueError("reader-size")
    def unique_keys(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError("reader-duplicate")
        return result

    rows = json.loads(raw, object_pairs_hook=unique_keys)
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_NODES:
        raise ValueError("reader-rows")
    for row in rows:
        if not isinstance(row, dict) or set(row) != FIELDS:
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
    return rows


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


def fresh_snapshot(window, require, category="form-reader"):
    window.active()
    child = None
    try:
        with tempfile.TemporaryFile() as output:
            try:
                child = subprocess.Popen(["/usr/bin/python3", "-EsB", str(Path(__file__).resolve()),
                                          str(window.process.pid), window.generation],
                                         stdout=output, stderr=subprocess.DEVNULL, start_new_session=True)
                require(child.wait(timeout=8) == 0, category + "-unavailable")
                output.seek(0)
                rows = decode_rows(output.read(MAX_REPLY + 1))
            finally:
                if child is not None:
                    require(retire(child), category + "-retirement")
    except (OSError, subprocess.SubprocessError, ValueError, TypeError):
        require(False, category + "-unavailable")
    finally:
        window.active()
    return rows


@contextmanager
def form_observation(window):
    previous = getattr(window, "_form_observation", False)
    window._form_observation = True
    try:
        yield
    finally:
        window._form_observation = previous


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


def original_process(pid, generation):
    uid, _, actual = proc_identity(pid)
    if uid == 0 or uid != os.geteuid() or actual != generation:
        raise ValueError("reader-identity")
    # The observer inherits the same private graphical and accessibility bus.
    raw = (Path("/proc") / str(pid) / "environ").read_bytes()
    environment = dict(pair.split(b"=", 1) for pair in raw.split(b"\0") if b"=" in pair)
    for key in ("DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS"):
        value = os.environ.get(key)
        if not value or environment.get(key.encode()) != os.fsencode(value):
            raise ValueError("reader-session")


def read_form(pid, generation):
    import pyatspi as at
    from gi.repository import GLib

    errors = (GLib.Error, RuntimeError, AttributeError, NotImplementedError, ValueError, OSError)
    original_process(pid, generation)
    records = []
    observed = {}
    tree_nodes = []
    form_rows = []
    visited = 0

    def check_node(node):
        node_pid = node.get_process_id()
        if node_pid not in observed:
            if not owned(node_pid, pid):
                raise ValueError("reader-owner")
            observed[node_pid] = proc_identity(node_pid)

    def normalize(value):
        value = " ".join((value or "").split())
        if len(value) > MAX_TEXT:
            raise ValueError("reader-text")
        return value

    def text(node, required=False):
        try:
            content = node.queryText()
            count = content.characterCount
        except errors:
            if required:
                raise
            return ""
        if not 0 <= count <= MAX_TEXT:
            raise ValueError("reader-text")
        try:
            value = content.getText(0, count)
        except errors:
            if required:
                raise
            return ""
        return normalize(value)

    def flags(node):
        state = node.getState()
        return sorted(flag for flag in STATES if state.contains(getattr(at, "STATE_" + flag)))

    def form_control(role, states):
        return role in FORM_ROLES and ("EDITABLE" in states or role == "check box" or "FOCUSABLE" in states)

    def relation_text(node, control, seen, depth=0):
        check_node(node)
        if node == control or node in seen or tree_nodes.count(node) != 1:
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

    def walk(node, depth):
        nonlocal visited
        visited += 1
        if visited > MAX_NODES or depth > 55:
            raise ValueError("reader-tree")
        check_node(node)
        tree_nodes.append(node)
        role = node.getRoleName()
        if role in FORM_ROLES or role == "label":
            # Even a new observer can see cached properties from a replaced editor.
            # Refresh the owned object before independently reading its form evidence.
            node.clear_cache()
            role = node.getRoleName()
        states = flags(node)
        name = normalize(node.name)
        form_field = form_control(role, states)
        rect = None
        try:
            extents = node.queryComponent().getExtents(at.DESKTOP_COORDS)
            rect = [extents.x, extents.y, extents.width, extents.height]
        except errors:
            if form_field and "FOCUSED" in states:
                raise
        if role == "section" and node.childCount == 0:
            role = "section-text"
        record = dict(name=name, labelled_by="", role=role,
                      text=text(node, required="EDITABLE" in states), states=states, rect=rect)
        records.append(record)
        if form_field:
            form_rows.append((node, record))
        for index in range(node.childCount):
            walk(node.getChildAtIndex(index), depth + 1)

    desktop = at.Registry.getDesktop(0)
    for index in range(desktop.childCount):
        root = desktop.getChildAtIndex(index)
        try:
            if not owned(root.get_process_id(), pid):
                continue
        except (OSError, ValueError, IndexError):
            continue
        walk(root, 0)
    for node, record in form_rows:
        check_node(node)
        node.clear_cache()
        if (tree_nodes.count(node) == 1 and node.getRoleName() == record["role"]
                and flags(node) == record["states"] and normalize(node.name) == record["name"]
                and text(node, required="EDITABLE" in record["states"]) == record["text"]):
            record["labelled_by"] = label(node)
    for node_pid, identity in observed.items():
        if proc_identity(node_pid) != identity or not owned(node_pid, pid):
            raise ValueError("reader-owner")
    original_process(pid, generation)
    return records


def main():
    # An unlinked private file is the only output channel; the child also
    # enforces the maximum size before writing or emitting anything.
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_REPLY, MAX_REPLY))
    if len(sys.argv) != 3 or not all(value.isdecimal() for value in sys.argv[1:]):
        return 1
    try:
        payload = json.dumps(read_form(int(sys.argv[1]), sys.argv[2]), ensure_ascii=False).encode()
        if len(payload) > MAX_REPLY:
            return 1
        decode_rows(payload)
        sys.stdout.buffer.write(payload)
        return 0
    except Exception:
        return 1


if __name__ == "__main__":
    sys.exit(main())
