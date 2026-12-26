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
    tree_index(rows)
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
    window.active()
    scoped = getattr(window, "_form_diagnostic", None) == HISTORY_DIAGNOSTIC
    child = None
    retirement_failed = False
    failure = None
    rows = None

    def reason(detail):
        return category + "-" + (detail if scoped else "unavailable")

    try:
        with tempfile.TemporaryFile() as output:
            try:
                args = ["/usr/bin/python3", "-EsB", str(Path(__file__).resolve()),
                        str(window.process.pid), window.generation]
                if scoped:
                    args.append("--manual-history")
                child = subprocess.Popen(args, stdout=output, stderr=subprocess.DEVNULL, start_new_session=True)
                status = child.wait(timeout=8)
                if status == 0:
                    output.seek(0)
                    payload = output.read(MAX_REPLY + 1)
                    try:
                        rows = decode_rows(payload)
                    except (ValueError, TypeError):
                        failure = reason("unavailable" if payload.startswith(FAULT_PREFIX) else "decode")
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
    require(not retirement_failed, category + "-retirement")
    require(failure is None, failure)
    return rows


@contextmanager
def form_observation(window, *, diagnostic=None):
    if diagnostic is not None and diagnostic != HISTORY_DIAGNOSTIC:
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


def read_form(pid, generation, *, history_diagnostic=False):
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
        raise ValueError("reader-tree")

    with operation("owner"):
        original_process(pid, generation)
    records = []
    observed = {}
    tree_nodes = {}
    bridge = WebKitBridge(pid, at)
    links = []
    form_rows = []
    visited = 0
    area = ""
    cues = {"Opportunities": "-opportunities", "Application packet": "-packet", "Saved versions": "-versions"}

    def check_node(node):
        with operation("owner"):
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

    def walk(node, parent, position, depth):
        nonlocal visited, area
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
        elif native_parent != parent:
            reason = ("forward-parent" + area if native_parent is None or bridge.edge is not None or position != 0
                      else "forward-bridge")
            with operation(reason):
                bridge.observe(node, parent, native_parent, position)
        role = native_role = node.getRoleName()
        states = flags(node)
        name = normalize(node.name)
        form_field = form_control(role, states)
        child_count = node.childCount
        if not 0 <= child_count <= MAX_NODES:
            raise ValueError("reader-tree")
        rect = None
        try:
            extents = node.queryComponent().getExtents(at.DESKTOP_COORDS)
            rect = [extents.x, extents.y, extents.width, extents.height]
        except errors:
            if form_field and "FOCUSED" in states:
                raise
        if role == "section" and child_count == 0:
            role = "section-text"
        record = dict(id=len(records), parent=None if parent is None else tree_nodes[parent], depth=depth,
                      name=name, labelled_by="", role=role,
                      text=text(node, required="EDITABLE" in states), states=states, rect=rect)
        records.append(record)
        if history_diagnostic and role == "heading" and "VISIBLE" in states:
            area = cues.get(name, cues.get(record["text"], area))
        tree_nodes[node] = record["id"]
        links.append((node, native_parent, parent, position, child_count, native_role, record))
        if form_field:
            form_rows.append((node, record))
        for index in range(child_count):
            walk(node.getChildAtIndex(index), node, index, depth + 1)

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
    for index, root in enumerate(roots):
        walk(root, None, index, 0)
    for node, record in form_rows:
        check_node(node)
        node.clear_cache()
        if (node.getRoleName() == record["role"]
                and flags(node) == record["states"] and normalize(node.name) == record["name"]
                and text(node, required="EDITABLE" in record["states"]) == record["text"]):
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
            if node.getRoleName() != native_role:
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
        if record["labelled_by"] and {"FOCUSED", "FOCUSABLE"} <= set(current_states):
            with operation("label"):
                if (current_states != record["states"] or normalize(node.name) != record["name"]
                        or text(node, required="EDITABLE" in current_states) != record["text"]
                        or label(node) != record["labelled_by"]):
                    reject("label")
    with operation("final-bridge"):
        bridge.verify(tree_nodes)
    with operation("final-root"):
        if roots != owned_roots():
            reject("final-root")
    tree_index(records)
    with operation("owner"):
        for node_pid, identity in observed.items():
            if proc_identity(node_pid) != identity or not owned(node_pid, pid):
                raise ValueError("reader-owner")
        original_process(pid, generation)
    return records


def main():
    # An unlinked private file is the only output channel; the child also
    # enforces the maximum size before writing or emitting anything.
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_REPLY, MAX_REPLY))
    scoped = sys.argv[3:] == ["--manual-history"]
    if len(sys.argv) != (4 if scoped else 3) or not all(value.isdecimal() for value in sys.argv[1:3]):
        return 1
    try:
        options = {"history_diagnostic": True} if scoped else {}
        payload = json.dumps(read_form(int(sys.argv[1]), sys.argv[2], **options), ensure_ascii=False).encode()
        if len(payload) > MAX_REPLY:
            return 1
        decode_rows(payload)
        sys.stdout.buffer.write(payload)
        return 0
    except HistoryReaderFault as failed:
        if scoped and len(failed.args) == 1 and failed.args[0] in HISTORY_CHILD_FAULTS:
            sys.stdout.buffer.write(FAULT_PREFIX + failed.args[0].encode("ascii"))
        return 1
    except Exception:
        return 1


if __name__ == "__main__":
    sys.exit(main())
