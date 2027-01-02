"""Physical input and read-only accessibility observation of an installed Linux window."""

from contextlib import contextmanager
import ctypes
import os
from pathlib import Path
import re
import signal
import subprocess
import time
from typing import NamedTuple

import pyatspi
from gi.repository import GLib

from installed_applicant_check import (
    CheckFailure, VISIBLE_TEXT_ROLES, confirmation_sentence, confirmation_time, require, sha, visible_text,
)


BUTTONS = ("push button", "button")
ENTRIES = ("entry", "text")
CHECKBOXES = ("check box",)
WRITING_CONTROLS = BUTTONS + ENTRIES + CHECKBOXES
WRITING_FOCUS = {"FOCUSED", "FOCUSABLE"}
STATES = ("FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED", "CHECKED", "EDITABLE")
ACCESS_ERRORS = (GLib.Error, RuntimeError, AttributeError, NotImplementedError, ValueError, OSError)


def input_command(*argv, reason="control-unavailable"):
    try:
        return subprocess.run(argv, capture_output=True, check=True, timeout=8).stdout.decode(errors="replace")
    except (OSError, subprocess.SubprocessError):
        raise CheckFailure(reason) from None


def normalize(text):
    return " ".join(text.split())


def process_start(pid):
    return (Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()[19]


def belongs(pid, owner):
    for _ in range(32):
        if pid == owner:
            return True
        if pid <= 1:
            return False
        try:
            pid = int((Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            return False
    return False


def owned_descendants(owner):
    observed = set()
    for path in Path("/proc").iterdir():
        if not path.name.isdigit():
            continue
        try:
            pid = int(path.name)
            if path.stat().st_uid == os.geteuid() and belongs(pid, owner):
                observed.add((pid, process_start(pid)))
        except (OSError, ValueError, IndexError):
            continue
    return observed


def descendants_gone(observed):
    for pid, generation in observed:
        try:
            if process_start(pid) == generation:
                return False
        except FileNotFoundError:
            pass
    return True


class ProcessRecord(NamedTuple):
    pid: int
    generation: str
    uid: int | None
    parent: int
    group: int
    session: int
    state: str


def arm_child_subreaper():
    libc = ctypes.CDLL(None, use_errno=True)
    enabled = ctypes.c_int()
    require(libc.prctl(36, 1, 0, 0, 0) == 0
            and libc.prctl(37, ctypes.byref(enabled), 0, 0, 0) == 0
            and enabled.value == 1, "session-start")


class ProcessOwnerError(ValueError):
    pass


def process_record(pid, *, ancestry_only=False):
    path = Path("/proc") / str(pid)
    try:
        directory = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC | os.O_NOFOLLOW)
        try:
            def read(name, limit):
                fd = os.open(name, os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW, dir_fd=directory)
                with os.fdopen(fd, "rb") as stream:
                    data = stream.read(limit + 1)
                if len(data) > limit:
                    raise ValueError("process record")
                return data

            stat = read("stat", 8192)
            fields = stat.rsplit(b")", 1)[1].split()
            if (not stat.startswith(str(pid).encode("ascii") + b" (")
                    or len(fields) < 20 or not fields[19].isdigit()):
                raise ValueError("process record")
            uid = None
            if not ancestry_only:
                owner = re.findall(rb"^Uid:[ 	]+([0-9]+)[ 	]+([0-9]+)[ 	]+([0-9]+)[ 	]+([0-9]+)$",
                                   read("status", 65_536), flags=re.MULTILINE)
                if len(owner) != 1:
                    raise ProcessOwnerError("process owner")
                uid = int(owner[0][1])
                if any(int(value) != uid for value in owner[0]):
                    raise ProcessOwnerError("process owner")
            opened = os.fstat(directory)
            named = path.stat()
            if (opened.st_dev, opened.st_ino) != (named.st_dev, named.st_ino):
                raise ValueError("process generation")
            return ProcessRecord(pid, fields[19].decode("ascii"), uid, int(fields[1]),
                                 int(fields[2]), int(fields[3]), fields[0].decode("ascii"))
        finally:
            os.close(directory)
    except (FileNotFoundError, ProcessLookupError):
        # A disappearing read is absence only after the name is gone.
        try:
            path.stat()
        except FileNotFoundError:
            return None
        raise ValueError("process record") from None


def ancestry_snapshot():
    records = {}
    seen = 0
    for entry in Path("/proc").iterdir():
        if not entry.name.isascii() or not entry.name.isdecimal():
            continue
        seen += 1
        if seen > 4096:
            raise ValueError("process inventory")
        row = process_record(int(entry.name), ancestry_only=True)
        if row is not None:
            records[row.pid] = row
    return records


def retirement_children(pid):
    process = Path("/proc") / str(pid)
    children = set()
    try:
        for thread in (process / "task").iterdir():
            if not thread.name.isdecimal():
                continue
            try:
                with (thread / "children").open("rb") as stream:
                    data = stream.read(32_769)
            except FileNotFoundError:
                # A retired thread can race its directory entry. A named
                # thread with unreadable child evidence remains unqualified.
                try:
                    thread.stat()
                except FileNotFoundError:
                    continue
                raise ValueError("process children") from None
            if len(data) > 32_768 or any(not item.isdigit() or int(item) <= 1 for item in data.split()):
                raise ValueError("process children")
            children.update(map(int, data.split()))
            if len(children) > 2048:
                raise ValueError("process children")
    except FileNotFoundError:
        if pid != os.getpid():
            try:
                process.stat()
            except FileNotFoundError:
                return children
        raise ValueError("process children") from None
    return children


def retirement_exclusions():
    try:
        own_pid = os.getpid()
        result = {}
        for pid in retirement_children(own_pid):
            row = process_record(pid)
            if row:
                require(row.parent == own_pid, "window-identity")
                result[pid] = row.generation
        return result
    except (OSError, ValueError, IndexError):
        raise CheckFailure("window-identity") from None


class WindowRetirement:
    reason = "window-close-adoption"

    def __init__(self, leader, exclusions):
        require(leader is not None and leader.group == leader.session == leader.pid
                and leader.uid == os.geteuid() and leader.parent == os.getpid(), "window-identity")
        self.leader = leader
        self.exclusions = dict(exclusions)
        self.tracked = {}
        self.pending_wait = {}

    def observe(self, reason="window-close-preclose"):
        """Authenticate only the processes reached from the original leader."""
        try:
            root = process_record(self.leader.pid)
            require(root is not None and root[:6] == self.leader[:6] and root.state != "Z", reason)
            rows = ancestry_snapshot()
            edges = {}
            for row in rows.values():
                edges.setdefault(row.parent, []).append(row)
            def exact(before, after):
                return before[:2] == after[:2] and before[3:6] == after[3:6]

            saved_root = rows.get(root.pid)
            require(saved_root is not None and exact(saved_root, root), reason)
            frontier = [root]
            seen = {root.pid}
            while frontier:
                parent = frontier.pop()
                for candidate in edges.get(parent.pid, ()):
                    child = process_record(candidate.pid)
                    if child is None:
                        continue
                    require(exact(candidate, child) and child.uid == root.uid and child.pid not in seen
                            and len(seen) < 2048 and child.pid not in self.exclusions, reason)
                    prior = self.tracked.setdefault(child.pid, child.generation)
                    require(prior == child.generation, reason)
                    seen.add(child.pid)
                    frontier.append(child)
                survivor = process_record(parent.pid)
                require(survivor is None or survivor[:6] == parent[:6], reason)
            leader = process_record(root.pid)
            require(leader is not None and leader[:6] == root[:6] and leader.state != "Z", reason)
        except (OSError, ValueError, IndexError):
            raise CheckFailure(reason) from None

    def sweep(self, deadline):
        """Reap only known exited children already adopted by this reader."""
        try:
            return self._sweep(deadline)
        except (OSError, ValueError, IndexError):
            raise CheckFailure(self.reason) from None

    def _sweep(self, deadline):
        own_pid = os.getpid()
        require(self.leader.parent == own_pid and self.leader.uid == os.geteuid()
                and process_record(self.leader.pid) is None, self.reason)
        adopted = retirement_children(own_pid)
        pending = []
        for pid in sorted(adopted | self.tracked.keys() | self.pending_wait.keys()):
            previous = self.pending_wait.get(pid)
            if previous is not None:
                require(pid in adopted and pid not in self.exclusions, "window-close-wait-pending")
                row = self._wait_record(pid, "window-close-wait-pending")
                require(row == previous, "window-close-wait-pending")
                pending.append((row, True))
                continue
            try:
                row = process_record(pid)
            except ProcessOwnerError:
                raise CheckFailure("window-close-adopted-owner") from None
            if row is None:
                continue
            if pid in self.exclusions:
                require(pid not in self.tracked and row.generation == self.exclusions[pid]
                        and row.parent == own_pid, self.reason)
                continue
            require(row.uid == self.leader.uid, "window-close-adopted-owner")
            if pid in adopted:
                require(row.parent == own_pid and
                        (pid in self.tracked or (row.group, row.session) == (self.leader.group, self.leader.session)),
                        "window-close-adopted-unknown")
                self.tracked.setdefault(pid, row.generation)
            require(self.tracked.get(pid) == row.generation, self.reason)
            pending.append((row, pid in adopted))

        remaining = False
        for row, is_adopted in pending:
            if not is_adopted or row.state != "Z":
                remaining = True
                continue
            # The direct child's zombie cannot recycle its PID while it is
            # still ours to wait for. A deferred wait must preserve that record.
            if time.monotonic() >= deadline:
                require(row.pid not in self.pending_wait, "window-close-expiry")
                remaining = True
                continue
            if not self._collect(row, deadline):
                remaining = True
        return not remaining

    @staticmethod
    def _wait_record(pid, reason):
        try:
            return process_record(pid)
        except (OSError, ValueError, IndexError):
            raise CheckFailure(reason) from None

    def _collect(self, row, deadline):
        reason = "window-close-wait-pending" if row.pid in self.pending_wait else "window-close-wait-identity"
        require(self._wait_record(row.pid, reason) == row, reason)
        if time.monotonic() >= deadline:
            require(row.pid not in self.pending_wait, "window-close-expiry")
            return False
        try:
            waited, status = os.waitpid(row.pid, os.WNOHANG)
        except (OSError, ValueError):
            raise CheckFailure("window-close-wait-failed") from None
        require(time.monotonic() < deadline, "window-close-expiry")
        require(type(waited) is int and type(status) is int, "window-close-wait-status")
        if waited == status == 0:
            reason = "window-close-wait-pending"
            require(self._wait_record(row.pid, reason) == row, reason)
            require(time.monotonic() < deadline, "window-close-expiry")
            self.pending_wait[row.pid] = row
            return False
        require(waited == row.pid and 0 <= status <= 0xffff
                and (os.WIFEXITED(status) or (status <= 0xff and os.WIFSIGNALED(status))),
                "window-close-wait-status")
        reason = "window-close-wait-present"
        require(self._wait_record(row.pid, reason) is None, reason)
        require(time.monotonic() < deadline, "window-close-expiry")
        self.pending_wait.pop(row.pid, None)
        return True


def get_text(node, *, writing=False):
    try:
        text = node.queryText()
    except NotImplementedError:
        return ""
    except ACCESS_ERRORS:
        if writing:
            raise
        return ""
    try:
        return normalize(text.getText(0, min(text.characterCount, 14000)))
    except ACCESS_ERRORS:
        if writing:
            raise
        return ""


def related_text(node, depth=0, *, writing=False):
    if depth > 3:
        return ""
    values = [node.name or "", get_text(node, writing=writing)]
    for index in range(min(node.childCount, 16)):
        values.append(related_text(node.getChildAtIndex(index), depth + 1, writing=writing))
    return normalize(" ".join(values))


def relations(node, kind, *, writing=False):
    values = []
    try:
        for relation in node.getRelationSet():
            if relation.getRelationType() != kind:
                continue
            for index in range(min(relation.getNTargets(), 12)):
                target = relation.getTarget(index)
                values.append(related_text(target, writing=writing))
    except ACCESS_ERRORS:
        if writing:
            raise
    return normalize(" ".join(values))


def _writing_label_text(node, depth=0):
    if depth > 3:
        return ()
    node.clear_cache()
    role = node.getRoleName()
    if depth and (role in BUTTONS + CHECKBOXES or
                  (role in ENTRIES and node.getState().contains(pyatspi.STATE_EDITABLE))):
        return ()
    # WebKit may expose the same label as both text and an accessible name.
    observed = [normalize(value.replace("\ufffc", ""))
                for value in (node.name or "", get_text(node, writing=True))]
    for index in range(min(node.childCount, 16)):
        observed.extend(_writing_label_text(node.getChildAtIndex(index), depth + 1))
    return tuple(dict.fromkeys(value for value in observed if value))


def _writing_labels(node):
    return tuple(_writing_label_text(relation.getTarget(index))
                 for relation in node.getRelationSet() if relation.getRelationType() == pyatspi.RELATION_LABELLED_BY
                 for index in range(min(relation.getNTargets(), 2)))


def _writing_value(node):
    text = node.queryText()
    count = text.characterCount
    return text.getText(0, count) if 0 <= count <= 14000 else None


def describe(node, *, writing=False):
    state = node.getState()
    role = node.getRoleName()
    if role == "section":
        if node.childCount == 0:
            role = "section-text"
    native_name = node.name
    name = normalize(native_name or "")
    text = get_text(node, writing=writing)
    result = {"name": name, "role": role, "text": text,
              "states": {name for name in STATES if state.contains(getattr(pyatspi, "STATE_" + name))}}
    if writing and (role in BUTTONS + CHECKBOXES
                    or role in ENTRIES and {"EDITABLE", "FOCUSABLE"} & result["states"]
                    or WRITING_FOCUS <= result["states"]):
        result.update(native_name=result["name"], control_identity=node)
        result["labels"] = _writing_labels(node)
        if role in ENTRIES and "EDITABLE" in result["states"]:
            result["value"] = _writing_value(node)
    elif not writing and not result["name"] and result["role"] in WRITING_CONTROLS:
        result["name"] = relations(node, pyatspi.RELATION_LABELLED_BY, writing=writing)
    if result["role"] in VISIBLE_TEXT_ROLES or "FOCUSED" in result["states"]:
        try:
            rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
            result["rect"] = (rect.x, rect.y, rect.width, rect.height)
        except NotImplementedError:
            if writing and "control_identity" in result:
                raise
            result["rect"] = None
        except ACCESS_ERRORS:
            if writing:
                raise
            result["rect"] = None
        try:
            description = node.description or ""
            description += " " + relations(node, pyatspi.RELATION_DESCRIBED_BY, writing=writing)
            result["description"] = normalize(description)
        except ACCESS_ERRORS:
            if writing:
                raise
            result["description"] = ""
    return result


def accessibility(pid, *, writing=False):
    records = []
    visited = 0

    def walk(node, depth):
        nonlocal visited
        visited += 1
        require(visited <= 1500 and depth <= 50, "accessibility-unavailable")
        try:
            if writing:
                node.clear_cache()
            records.append(describe(node, writing=writing))
            for index in range(node.childCount):
                walk(node.getChildAtIndex(index), depth + 1)
        except ACCESS_ERRORS:
            if writing:
                raise
            return

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        size = desktop.childCount
        owned = []
        if writing:
            require(0 < size <= 1500, "accessibility-unavailable")
        for index in range(size):
            child = desktop.getChildAtIndex(index)
            if belongs(child.get_process_id(), pid):
                if writing:
                    owned.append(child)
                else:
                    walk(child, 0)
        if writing:
            require(len(owned) == 1, "accessibility-unavailable")
            walk(owned[0], 0)
            require(desktop.childCount == size and records, "accessibility-unavailable")
    except ACCESS_ERRORS:
        if writing:
            raise CheckFailure("accessibility-unavailable") from None
        return []
    return records


def blob(tree):
    return normalize(" ".join(part for node in tree for part in (node["name"], node["text"])))


def controls(tree, name, roles):
    return [node for node in tree if node["name"] == name and node["role"] in roles
            and {"ENABLED", "SENSITIVE"} <= node["states"]]


def _writing_control(rows, name, roles, reason):
    candidates = [row for row in rows if "native_name" in row
                  and (row["native_name"] == name or any(name in label for label in row["labels"]))]
    require(len(candidates) <= 1, reason)
    if not candidates:
        return None
    node, = candidates
    labels = node["labels"]
    require(node["role"] in roles and node["native_name"] in ("", name)
            and (not labels or labels == ((name,),)), reason)
    required = {"VISIBLE", "SENSITIVE", "ENABLED", "FOCUSABLE"}
    if roles == ENTRIES:
        required.add("EDITABLE")
    return node if required <= node["states"] else None


def _writing_focus_owners(rows):
    return [row for row in rows if WRITING_FOCUS <= row["states"]
            and row["role"] not in ("document web", "scroll pane", "application", "frame")]


def _writing_focused(rows, node):
    focused = _writing_focus_owners(rows)
    return len(focused) == 1 and focused[0] is node


def _require_original_direction(rows, original, direction, reason):
    field = _writing_control(rows, "Direction", ENTRIES, reason)
    require(field is not None and field["control_identity"] == original["control_identity"]
            and field.get("value") == direction, reason)


def _writing_in_view(node, client):
    rect = node.get("rect")
    left, top, width, height = client
    return (rect and rect[2] > 0 and rect[3] > 0 and {"VISIBLE", "SHOWING"} <= node["states"]
            and left - 1 <= rect[0] and top - 1 <= rect[1] and rect[0] + rect[2] <= left + width + 1
            and rect[1] + rect[3] <= top + height + 1)


def _direction_review(node, rows, client, direction):
    description = ("Synthetic writing applicant", direction, "Italian", "across goals")
    visible = visible_text(rows, client)
    return (all(value in visible for value in ("Review your direction", *description))
            and all(value in node["description"] for value in description))


def group_gone(pid):
    try:
        os.killpg(pid, 0)
        return False
    except ProcessLookupError:
        return True


def force_group(process):
    for sig in (signal.SIGTERM, signal.SIGKILL):
        if group_gone(process.pid):
            break
        try:
            os.killpg(process.pid, sig)
        except ProcessLookupError:
            break
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
    return group_gone(process.pid)


class Desktop:
    def __init__(self, launcher, digest):
        self.launcher = launcher
        self.image = launcher.resolve(strict=True)
        self.digest = digest
        self.manager = None
        self.past_processes = set()

    def __enter__(self):
        try:
            require(re.fullmatch(r":[0-9]+", os.environ.get("DISPLAY", "")) and
                    Path(os.environ["XAUTHORITY"]).is_file() and bool(os.environ["DBUS_SESSION_BUS_ADDRESS"]), "session-start")
            input_command("dbus-update-activation-environment", "DISPLAY", "XAUTHORITY", reason="session-start")
            keys = input_command("gsettings", "list-keys", "org.gnome.desktop.interface", reason="session-start")
            if "toolkit-accessibility" in keys.splitlines():
                input_command("gsettings", "set", "org.gnome.desktop.interface", "toolkit-accessibility", "true", reason="session-start")
            input_command("gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
                          "--method", "org.a11y.Bus.GetAddress", reason="accessibility-unavailable")
            self.manager = subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            for _ in range(60):
                require(self.manager.poll() is None, "session-start")
                if subprocess.run(["wmctrl", "-m"], capture_output=True, timeout=3).returncode == 0:
                    return self
                time.sleep(0.1)
            raise CheckFailure("session-start")
        except Exception:
            if self.manager:
                force_group(self.manager)
            raise

    def __exit__(self, exc_type, exc_value, traceback):
        if self.manager and not force_group(self.manager) and exc_type is None:
            raise CheckFailure("scope-retirement")

    @contextmanager
    def launch(self):
        require(self.launcher.resolve(strict=True) == self.image and sha(self.image.read_bytes()) == self.digest, "window-identity")
        arm_child_subreaper()
        exclusions = retirement_exclusions()
        process = subprocess.Popen([self.launcher], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        app = None
        try:
            generation = process_start(process.pid)
            require((process.pid, generation) not in self.past_processes, "window-identity")
            self.past_processes.add((process.pid, generation))
            app = Window(process, generation, self.image, self.digest)
            try:
                leader = process_record(process.pid)
            except (OSError, ValueError, IndexError):
                raise CheckFailure("window-identity") from None
            require(leader is not None and leader.generation == generation, "window-identity")
            app.retirement = WindowRetirement(leader, exclusions)
            app.ready()
            yield app
            require(app.closed, "window-close-unclosed")
        finally:
            if not app or not app.closed:
                force_group(process)


class Window:
    def __init__(self, process, generation, image, digest):
        self.process, self.generation, self.image, self.digest = process, generation, image, digest
        self.window = None
        self.viewport = None
        self.descendants = set()
        self.retirement = None
        self.closed = False
        self.confirm_pressed = None
        self.sentences_seen = {}
        self._reviewed_direction = None

    def identity(self):
        pid = self.process.pid
        proc = Path("/proc") / str(pid)
        require(self.process.poll() is None and proc.stat().st_uid == os.geteuid()
                and process_start(pid) == self.generation and (proc / "exe").resolve(strict=True) == self.image, "window-identity")

    def ready(self):
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            require(self.process.poll() is None, "window-start")
            listing = subprocess.run(["wmctrl", "-lp"], capture_output=True, timeout=3)
            if listing.returncode == 0:
                rows = [line.split(None, 4) for line in listing.stdout.decode(errors="replace").splitlines()]
                matches = [row for row in rows if len(row) == 5 and row[2] == str(self.process.pid) and row[4] == "Kareero"]
                if matches:
                    require(len(matches) == 1, "window-identity")
                    self.window = matches[0][0]
                    self.identity()
                    input_command("wmctrl", "-ia", self.window, reason="window-identity")
                    for _ in range(30):
                        current = input_command("xdotool", "getactivewindow", reason="window-identity").strip()
                        if current.isdigit() and int(current) == int(self.window, 16):
                            break
                        time.sleep(0.1)
                    else:
                        raise CheckFailure("window-identity")
                    self.wait(lambda tree: bool(controls(tree, "Today", BUTTONS)), "accessibility-unavailable", seconds=25)
                    self.observe_retirement(ready=True)
                    rect = self.client()
                    require(rect[2] >= 600 and rect[3] >= 480, "window-identity")
                    self.viewport = {"width": rect[2], "height": rect[3]}
                    return
            time.sleep(0.15)
        raise CheckFailure("window-start")

    def active(self):
        self.identity()
        actual = input_command("xdotool", "getactivewindow", reason="window-identity").strip()
        require(actual.isdigit() and int(actual) == int(self.window, 16), "window-identity")

    def client(self):
        info = input_command("xwininfo", "-id", self.window, reason="window-identity")
        fields = [re.search(pattern, info) for pattern in (r"Absolute upper-left X:\s+(-?\d+)",
                  r"Absolute upper-left Y:\s+(-?\d+)", r"Width:\s+(\d+)", r"Height:\s+(\d+)")]
        require(all(fields), "window-identity")
        return tuple(int(match.group(1)) for match in fields)

    def wait(self, predicate, reason="control-unavailable", seconds=15):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.identity()
            tree = accessibility(self.process.pid)
            if tree and predicate(tree):
                return tree
            time.sleep(0.12)
        raise CheckFailure(reason)

    def texts(self, *values, reason="control-unavailable", note=None):
        def shown(tree):
            client = self.client()
            if note is not None:
                note(tree, client)
            screen = visible_text(tree, client)
            return all(value in screen for value in values)

        return self.wait(shown, reason)

    def focused_review(self, name, *values):
        self.focus(name)
        tree = self.texts(*values, reason="review-association")
        focused = [node for node in controls(tree, name, BUTTONS) if "FOCUSED" in node["states"]]
        require(len(focused) == 1, "review-association")
        self.visible(focused[0])
        return focused[0], visible_text(tree, self.client())

    def key(self, key):
        self.active()
        input_command("xdotool", "key", "--clearmodifiers", key)

    def focus(self, name, roles=BUTTONS):
        self.wait(lambda tree: bool(controls(tree, name, roles)))
        for _ in range(55):
            self.active()
            tree = accessibility(self.process.pid)
            focused = [node for node in controls(tree, name, roles) if "FOCUSED" in node["states"]]
            if focused:
                require(len(focused) == 1, "control-unavailable")
                node = focused[0]
                self.visible(node)
                return node
            self.key("Tab")
            time.sleep(0.07)
        raise CheckFailure("control-unavailable")

    def visible(self, node):
        rect = node.get("rect")
        left, top, width, height = self.client()
        require(rect and rect[2] > 0 and rect[3] > 0 and "SHOWING" in node["states"] and
                left - 1 <= rect[0] and top - 1 <= rect[1] and rect[0] + rect[2] <= left + width + 1
                and rect[1] + rect[3] <= top + height + 1, "control-unavailable")

    def click(self, name):
        self.focus(name)
        self.key("Return")

    def type(self, name, value):
        self.focus(name, ENTRIES)
        self.active()
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "12", value)

    def open_profile(self):
        self.click("Career profile")
        self.texts("Career profile", "Open applicant setup")

    def create_fact(self, contribution, source):
        self.click("Add a fact")
        self.type("What did you do?", contribution)
        self.type("Source reference", source)
        self.click("Review fact")
        self.texts(contribution, source)
        self.click("Confirm and save")
        self.wait(lambda tree: contribution in visible_text(tree, self.client()) and source in visible_text(tree, self.client())
                  and bool(controls(tree, "Open applicant setup", BUTTONS)), "native-state", seconds=25)

    def create_goal(self, title):
        self.click("Today")
        self.click("Create a goal")
        self.type("Goal title", title)
        self.click("Save goal")
        self.texts(title, "Goal saved on this device")

    def find_goal(self, title):
        self.texts(title)
        # The earlier-goals list is read through the data folder check; Today alone is not.
        self.click("Find an earlier goal")
        self.texts("No earlier goals to open.")

    def open_setup(self):
        self.click("Open applicant setup")
        unavailable = "Applicant setup is unavailable in this workspace."
        tree = self.wait(lambda rows: bool(controls(rows, "Display name", ENTRIES)) or unavailable in visible_text(rows, self.client()),
                         "setup-unavailable", seconds=25)
        return unavailable not in visible_text(tree, self.client())

    def review_applicant(self, applicant):
        self.type("Display name", applicant)
        self.click("Review a separate new applicant")
        confirm, screen = self.focused_review("Confirm this applicant", "Proposed applicant", applicant,
                                              "New workspace code", "No direction will be saved.")
        description = confirm["description"]
        cue = re.search(r"New workspace code\s+([0-9a-f]{6}-[0-9a-f]{6})", description)
        require(applicant in description and "No direction will be saved." in description and cue
                and cue.group(1) in screen, "review-association")
        return sha(cue.group(1).encode())

    def confirm_applicant(self):
        self.focus("Confirm this applicant")
        self.confirm_pressed = time.time()
        self.key("Return")
        self.texts("Applicant confirmed for this workspace.", "You can now set writing preferences in Settings.",
                   reason="enrollment-unavailable", note=self.note_confirmation)

    def note_confirmation(self, tree, client):
        """Keep when the wait first saw each sentence after the press."""
        self.sentences_seen.setdefault(confirmation_sentence(tree, client)[0], time.time())

    def confirmation_shown(self):
        return confirmation_sentence(accessibility(self.process.pid), self.client())

    def open_preferences(self, applicant, state):
        self.click("Settings")
        self.click("Writing preferences")
        self.texts("Applicant · " + applicant, state, reason="writing-unavailable")

    def _writing_snapshot(self):
        self.active()
        rows = accessibility(self.process.pid, writing=True)
        client = self.client()
        self.active()
        return rows, client

    def _writing_focus(self, name, roles, reason):
        deadline = time.monotonic() + 15
        target = None
        arrived = False
        tabs = 0
        while time.monotonic() < deadline:
            rows, client = self._writing_snapshot()
            require(time.monotonic() < deadline, reason)
            node = _writing_control(rows, name, roles, reason)
            if target is not None:
                require(node is not None and node["control_identity"] == target, reason)
            if node is not None:
                target = node["control_identity"]
                if "FOCUSED" in node["states"]:
                    require(_writing_focused(rows, node), reason)
                    arrived = True
                    if _writing_in_view(node, client):
                        return node
                else:
                    require(not arrived and tabs < 55 and len(_writing_focus_owners(rows)) <= 1, reason)
                    self.key("Tab")
                    tabs += 1
            time.sleep(0.07)
        raise CheckFailure(reason)

    def _writing_readback(self, name, roles, target, reason, accepts, *, pending_reason=None, confirm_context=None):
        deadline = time.monotonic() + 15
        refusal = reason
        while time.monotonic() < deadline:
            rows, client = self._writing_snapshot()
            require(time.monotonic() < deadline, refusal)
            if confirm_context is not None:
                confirm_context(rows)
            node = _writing_control(rows, name, roles, reason)
            require(node is not None and node["control_identity"] == target["control_identity"]
                    and _writing_focused(rows, node), reason)
            refusal = reason
            if _writing_in_view(node, client):
                if accepts(node, rows, client):
                    return
                refusal = pending_reason or reason
            time.sleep(0.12)
        raise CheckFailure(refusal)

    def _focus_writing_italian(self, field, direction):
        binding = "writing-italian-binding"
        focus = "writing-italian-focus"
        visibility = "writing-italian-visibility"
        deadline = time.monotonic() + 15
        pinned = None
        tabbed_from = []
        arrived = False
        refusal = binding
        while time.monotonic() < deadline:
            rows, client = self._writing_snapshot()
            require(time.monotonic() < deadline, refusal)
            _require_original_direction(rows, field, direction, binding)
            node = _writing_control(rows, "Italian", CHECKBOXES, binding)
            if pinned is not None:
                require(node is not None and node["control_identity"] == pinned, binding)
            if node is not None:
                pinned = node["control_identity"]
                require(pinned is not None, binding)
                require("CHECKED" not in node["states"], "review-association")
                owners = _writing_focus_owners(rows)
                require(len(owners) <= 1, focus)
                owner = owners[0] if owners else None
                refusal = focus
                if owner is node:
                    arrived = True
                    if _writing_in_view(node, client):
                        return node
                    refusal = visibility
                else:
                    require(not arrived and "FOCUSED" not in node["states"], focus)
                    identity = owner.get("control_identity") if owner is not None and "VISIBLE" in owner["states"] else None
                    # A second key needs fresh evidence that the first key
                    # reached a distinct native control.
                    if identity is not None and identity not in tabbed_from:
                        require(len(tabbed_from) < 55, focus)
                        self.key("Tab")
                        tabbed_from.append(identity)
            time.sleep(0.07)
        raise CheckFailure(refusal)

    def review_direction(self, direction):
        self._reviewed_direction = None
        self._writing_focus("Add a writing preference", BUTTONS, "writing-add")
        self.key("Return")
        field = self._writing_focus("Direction", ENTRIES, "writing-text")
        require(field.get("value") == "", "writing-text")
        self.active()
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "12", direction)
        self._writing_readback("Direction", ENTRIES, field, "writing-text",
                                lambda node, _rows, _client: node.get("value") == direction)
        check = self._focus_writing_italian(field, direction)
        self.key("space")
        readback = "writing-italian-readback"
        self._writing_readback("Italian", CHECKBOXES, check, readback,
                                lambda node, _rows, _client: "CHECKED" in node["states"],
                                confirm_context=lambda rows: _require_original_direction(rows, field, direction, readback))
        self._writing_focus("Review direction", BUTTONS, "writing-review")
        self.key("Return")
        button = self._writing_focus("Save direction", BUTTONS, "writing-save-confirmation")
        self._writing_readback("Save direction", BUTTONS, button, "writing-save-confirmation",
                                lambda node, rows, client: _direction_review(node, rows, client, direction),
                                pending_reason="review-association")
        self._reviewed_direction = direction, button["control_identity"]

    def save_direction(self, direction):
        review, self._reviewed_direction = self._reviewed_direction, None
        require(review is not None and review[0] == direction, "review-association")
        rows, client = self._writing_snapshot()
        button = _writing_control(rows, "Save direction", BUTTONS, "review-association")
        require(button is not None and button["control_identity"] == review[1]
                and _writing_focused(rows, button) and _writing_in_view(button, client)
                and _direction_review(button, rows, client, direction), "review-association")
        self.key("Return")
        self.texts("Save direction: original change confirmed.", reason="writing-unavailable")
        return self.read_direction(direction)

    def read_direction(self, direction, expected_time=None):
        observed = self.texts("Current", direction, "Entered by you", "Italian", "Confirmed", reason="writing-unavailable")
        return confirmation_time(visible_text(observed, self.client()), expected_time)

    def view_source(self, direction, expected_time):
        self.click("View source")
        observed = self.texts("Original direction", direction, "Entered by you", "Italian", "Confirmed")
        confirmation_time(visible_text(observed, self.client()), expected_time)

    def return_source(self):
        self.click("Back to writing preferences")
        tree = self.wait(lambda tree: any("FOCUSED" in node["states"] for node in controls(tree, "View source", BUTTONS)))
        focused = [node for node in controls(tree, "View source", BUTTONS) if "FOCUSED" in node["states"]]
        require(len(focused) == 1, "control-unavailable")
        self.visible(focused[0])

    def check_last_change(self, direction, expected_time):
        self.click("Check last change")
        self.texts("The original change was saved.", "Current", direction, "Italian")
        self.read_direction(direction, expected_time)

    def observe_retirement(self, *, ready=False):
        if self.retirement is None:
            self.descendants.update(owned_descendants(self.process.pid))
        else:
            if ready:
                self.retirement.observe("window-retirement-ready")
            else:
                self.retirement.observe()

    def close(self):
        require(not self.closed, "window-close-already-closed")
        self.observe_retirement()
        self.key("Alt+F4")
        try:
            status = self.process.wait(timeout=18)
        except subprocess.TimeoutExpired:
            raise CheckFailure("window-close-timeout") from None
        except (OSError, ValueError):
            raise CheckFailure("window-close-exit", "unreadable") from None
        if type(status) is not int:
            raise CheckFailure("window-close-exit", "unreadable")
        if status != 0:
            raise CheckFailure("window-close-exit", status)

        def original_group_gone():
            try:
                return group_gone(self.process.pid)
            except OSError:
                raise CheckFailure("window-close-group") from None

        def original_descendants_gone():
            if self.retirement is not None:
                return self.retirement.sweep(deadline)
            try:
                return descendants_gone(self.descendants)
            except (OSError, IndexError, ValueError):
                raise CheckFailure("window-close-descendants") from None

        deadline = time.monotonic() + 8
        if self.retirement is None:
            while (not original_group_gone() or not original_descendants_gone()) and time.monotonic() < deadline:
                time.sleep(0.1)
        else:
            # Always allow the adopted-child sweep even while that child
            # still keeps the original process group present.
            while True:
                descendants_retired = original_descendants_gone()
                group_retired = original_group_gone()
                if group_retired and descendants_retired:
                    break
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise CheckFailure("window-close-expiry" if group_retired else "window-close-group")
                time.sleep(min(0.1, remaining))
        require(original_group_gone(), "window-close-group")
        require(original_descendants_gone(), "window-close-descendants")
        try:
            image_matches = sha(self.image.read_bytes()) == self.digest
        except OSError:
            raise CheckFailure("window-close-image") from None
        require(image_matches, "window-close-image")
        self.closed = True
