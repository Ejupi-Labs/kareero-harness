"""Own the installed Linux X11 window and read its native accessibility tree."""

from collections.abc import Callable
from dataclasses import dataclass
from functools import wraps
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
from time import monotonic, sleep

from journey_protocol import CommandFailure, JourneyFailure, NATIVE_FAILURES, NativeReadFailure
from keyboard_window import AccessibleRow


_REASONS = frozenset({
    "image", "process", "window", "foreground", "geometry", "native",
    "input", "retirement", "command",
})
_TITLE = "Kareero"
_CLIENT_SIZE = (960, 700)
_DISPLAY_SIZE = (1280, 900)
_KEYS = frozenset({"Tab", "Return", "space", "ctrl+a"})
_STATES = (
    "VISIBLE", "SHOWING", "FOCUSED", "ENABLED", "SENSITIVE", "EDITABLE", "CHECKED",
    "ACTIVE", "EXPANDED", "EXPANDABLE", "COLLAPSED", "DEFUNCT",
)
_TEXT_ROLES = {
    "heading", "paragraph", "static", "label", "text", "entry", "section",
    "status bar", "description term", "description value", "term", "definition",
}


class WindowFailure(JourneyFailure):
    def __init__(self, reason: str):
        self.reason = reason if reason in _REASONS else "window"
        RuntimeError.__init__(self, self.reason)


def _closed(reason):
    def decorate(function):
        @wraps(function)
        def guarded(*args, **kwargs):
            try:
                return function(*args, **kwargs)
            except JourneyFailure:
                raise
            except Exception:
                _require(False, reason)
        return guarded
    return decorate


def _require(condition, reason):
    if not condition:
        if reason in NATIVE_FAILURES:
            raise NativeReadFailure(reason) from None
        raise WindowFailure(reason) from None


_COMMAND_OPERATION = {
    ("xdotool", "getactivewindow"): "active",
    ("xdotool", "getwindowfocus"): "raw-focus",
    ("xdotool", "key"): "key",
    ("xdotool", "type"): "text",
    ("wmctrl", "-lp"): "enumerate",
    ("wmctrl", "-ia"): "activate",
    ("wmctrl", "-ir"): "resize",
    ("wmctrl", "-ic"): "close",
    ("xwininfo", "-id"): "geometry",
}


@_closed("command")
def _command(*arguments: str) -> bytes:
    operation = _COMMAND_OPERATION.get(arguments[:2], "")
    if arguments == ("xdotool", "key", "--clearmodifiers", "Tab"):
        operation = "tab"
    try:
        result = subprocess.run(arguments, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=4, check=False)
    except subprocess.TimeoutExpired:
        raise CommandFailure(operation, "timeout") from None
    except OSError:
        raise CommandFailure(operation, "launch") from None
    if result.returncode != 0:
        raise CommandFailure(operation, "exit")
    if len(result.stdout) > 65536:
        raise CommandFailure(operation, "output")
    return result.stdout


def _wait(read, seconds: float, reason: str):
    deadline = monotonic() + seconds
    while True:
        value = read()
        if value is not None and value is not False:
            return value
        _require(monotonic() < deadline, reason)
        sleep(0.06)


@_closed("window")
def _owned_xid(raw: bytes, pid: int, *, allow_missing: bool = False) -> int | None:
    lines = raw.decode("utf-8").splitlines()
    _require(len(lines) <= 120, "window")
    candidates = []
    identifiers = set()
    for line in lines:
        fields = line.split(None, 4)
        _require(len(fields) >= 4 and len(line) <= 1024, "window")
        xid, workspace, owner, _ = fields[:4]
        name = fields[4] if len(fields) == 5 else ""
        _require(re.fullmatch(r"0x[0-9a-fA-F]{1,8}", xid) and re.fullmatch(r"-?\d{1,6}", workspace)
                 and re.fullmatch(r"\d{1,10}", owner), "window")
        native_id = int(xid, 16)
        _require(native_id > 0 and native_id not in identifiers, "window")
        identifiers.add(native_id)
        if int(owner) == pid or name == _TITLE:
            _require(int(owner) == pid and name == _TITLE, "window")
            candidates.append(native_id)
    _require(len(candidates) <= 1 and (candidates or allow_missing), "window")
    return candidates[0] if candidates else None


@_closed("geometry")
def _client_box(raw: bytes) -> tuple[int, int, int, int]:
    text = raw.decode("utf-8")
    fields = ("Absolute upper-left X", "Absolute upper-left Y", "Width", "Height")
    values = []
    for field in fields:
        found = re.findall(rf"(?m)^[ \t]*{field}:[ \t]*(-?\d{{1,5}})[ \t]*$", text)
        _require(len(found) == 1, "geometry")
        values.append(int(found[0]))
    _require(len(re.findall(r"(?m)^[ \t]*Map State:[ \t]*IsViewable[ \t]*$", text)) == 1, "geometry")
    x, y, width, height = values
    _require(0 <= x and 0 <= y and width > 0 and height > 0
             and x + width <= _DISPLAY_SIZE[0] and y + height <= _DISPLAY_SIZE[1], "geometry")
    return x, y, width, height


@dataclass(frozen=True)
class _ClientProcess:
    parent: int
    group: int
    session: int
    start: int
    uid: int
    inode: int


def _process_stamp(pid: int) -> _ClientProcess:
    proc = Path("/proc") / str(pid)
    meta = proc.stat()
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    if fields[0] in ("Z", "X"):
        raise ProcessLookupError
    return _ClientProcess(parent=int(fields[1]), group=int(fields[2]), session=int(fields[3]),
                          start=int(fields[19]), uid=meta.st_uid, inode=meta.st_ino)


@_closed("image")
def _installed_image(image: Path, binary_sha256: str) -> tuple[Path, tuple[int, int]]:
    _require(re.fullmatch(r"[a-f0-9]{64}", binary_sha256), "image")
    resolved = image.resolve(strict=True)
    flags = os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC | os.O_NOFOLLOW
    with os.fdopen(os.open(resolved, flags), "rb") as stream:
        original = os.fstat(stream.fileno())
        _require(stat.S_ISREG(original.st_mode) and original.st_mode & stat.S_IXUSR
                 and not original.st_mode & (stat.S_IWGRP | stat.S_IWOTH)
                 and 0 < original.st_size <= 1024**3, "image")
        _require(hashlib.file_digest(stream, "sha256").hexdigest() == binary_sha256, "image")
        current = resolved.stat()
        _require((current.st_dev, current.st_ino, current.st_size, current.st_mtime_ns, current.st_ctime_ns)
                 == (original.st_dev, original.st_ino, original.st_size, original.st_mtime_ns, original.st_ctime_ns), "image")
        return resolved, (original.st_dev, original.st_ino)


def _current_image(pid: int) -> tuple[Path, tuple[int, int]]:
    link = Path("/proc") / str(pid) / "exe"
    meta = link.stat()
    return link.resolve(strict=True), (meta.st_dev, meta.st_ino)


def _children(pid: int) -> tuple[int, ...]:
    tasks = Path("/proc") / str(pid) / "task"
    found = set()
    for index, task in enumerate(tasks.iterdir()):
        _require(index < 512, "process")
        try:
            raw = (task / "children").read_text()
        except FileNotFoundError:
            continue
        _require(len(raw) <= 4096, "process")
        found.update(map(int, raw.split()))
        _require(len(found) <= 127 and all(child > 0 for child in found), "process")
    return tuple(sorted(found))


def _bounded_text(value, *, editable: bool = False) -> str:
    _require(isinstance(value, str) and len(value) <= 8192 and "\x00" not in value, "native-text")
    return value if editable else " ".join(value.split())


@_closed("native-text")
def _node_text(node, role: str, interfaces, states) -> str:
    if "Text" not in interfaces or role not in _TEXT_ROLES:
        return ""
    content = node.queryText()
    length = content.characterCount
    _require(type(length) is int and 0 <= length <= 8192, "native-text")
    text = content.getText(0, length) if length else ""
    _require(isinstance(text, str) and len(text) == length and content.characterCount == length, "native-text")
    return _bounded_text(text, editable="EDITABLE" in states)


@_closed("native-read")
def _xml_roles(node) -> str:
    attributes = node.getAttributes()
    _require(len(attributes) <= 128, "native-read")
    if isinstance(attributes, dict):
        roles = attributes.get("xml-roles", "")
    else:
        matches = [item.split(":", 1)[1] for item in attributes if item.startswith("xml-roles:")]
        _require(len(matches) <= 1, "native-read")
        roles = matches[0] if matches else ""
    _require(isinstance(roles, str) and re.fullmatch(r"[A-Za-z0-9_\- ]{0,256}", roles), "native-read")
    return roles


@_closed("native-read")
def _native_rows(frame, library, belongs: Callable[[int], bool]) -> list[AccessibleRow]:
    rows: list[AccessibleRow] = []
    deadline = monotonic() + 6

    def owned(node):
        _require(node is not None and belongs(node.get_process_id()), "native-owner")

    def source_class(role):
        if role == "check box":
            return "checkbox"
        if role in ("heading", "article"):
            return role
        if role in ("landmark", "section", "panel"):
            return "region"
        if role in ("push button", "button", "entry", "combo box", "radio button"):
            return "control"
        return "other"

    def require_label(condition, detail, source, issue):
        if not condition:
            raise NativeReadFailure("native-label", label_detail=detail,
                                    label_source=source, label_issue=issue) from None

    def label_bridge(check):
        @wraps(check)
        def guarded(source, *args):
            try:
                return check(source, *args)
            except JourneyFailure:
                raise
            except Exception:
                raise NativeReadFailure("native-label", label_detail="bridge",
                                        label_source=source, label_issue="interface") from None
        return guarded

    @label_bridge
    def label_target(source, node):
        target = None
        relations = node.getRelationSet()
        require_label(len(relations) <= 32, "cardinality", source, "relation-count")
        for relation in relations:
            if relation.getRelationType() != library.RELATION_LABELLED_BY:
                continue
            require_label(target is None, "duplicate", source, "relation-duplicate")
            count = relation.getNTargets()
            require_label(type(count) is int and count == 1, "cardinality", source, "relation-count")
            target = relation.getTarget(0)
            owned(target)
        return target

    label_targets = []
    by_path = {}
    children = {}
    label_text_roles = {"label", "static", "text", "paragraph"}

    def current(source, row):
        path = row["path"]
        for depth in range(len(path)):
            _require(monotonic() < deadline, "native-limit")
            parent = by_path[path[:depth]]["identity"]
            node = parent[path[depth]]
            owned(node)
            require_label(node == by_path[path[:depth + 1]]["identity"], "conflict", source, "owner")
        state = row["identity"].getState()
        require_label(not (hasattr(library, "STATE_DEFUNCT") and state.contains(library.STATE_DEFUNCT)),
                      "conflict", source, "state")
        for flag in ("VISIBLE", "SHOWING"):
            if hasattr(library, f"STATE_{flag}"):
                require_label(state.contains(getattr(library, f"STATE_{flag}")) == (flag in row["states"]),
                              "conflict", source, "state")

    def literal(source, name, value):
        require_label("\ufffc" not in name and "\ufffc" not in value, "literal", source, "nonliteral")
        require_label(not name or not value or name == value, "conflict", source, "name-mismatch")
        return name or value

    @label_bridge
    def resolve_label(source, row, target):
        _require(monotonic() < deadline, "native-limit")
        matches = [candidate for candidate in rows if candidate["identity"] == target]
        require_label(len(matches) == 1, "conflict", source, "target-binding")
        require_label(sum(candidate["identity"] == row["identity"] for candidate in rows) == 1, "conflict", source, "source-binding")
        label, = matches
        require_label(label is not row, "conflict", source, "target-binding")
        require_label(label["role"] in label_text_roles | {"heading"}, "conflict", source, "target-role")
        require_label("EDITABLE" not in label["states"], "conflict", source, "target-editable")
        current(source, row)
        current(source, label)
        owned(target)

        direct = children.get(label["path"], ())
        wraps_control = (row["path"][:-1] == label["path"] and row["role"] == "check box"
                         and label["role"] in label_text_roles)
        required_states = row["states"] & {"VISIBLE", "SHOWING"}
        if row["role"] == "check box" and "VISIBLE" in required_states:
            require_label("VISIBLE" in label["states"], "conflict", source, "visibility")
        text = label["text"]
        marker = wraps_control and "\ufffc" in text
        if marker:
            require_label(text.count("\ufffc") == 1, "conflict", source, "nonliteral")
        value = literal(source, label["name"], "" if marker else text)
        # A wrapping label contributes its own text and at most one literal leaf.
        # The checkbox is identified by its exact scanned path and contributes no text.
        others = [child for child in direct if not wraps_control or child["path"] != row["path"]]
        require_label(len(others) <= 1, "conflict", source, "child-count")
        if others:
            child, = others
            require_label(child["role"] in label_text_roles and "EDITABLE" not in child["states"]
                          and not children.get(child["path"]), "conflict", source, "child-shape")
            require_label(required_states <= child["states"] and required_states <= label["states"],
                          "conflict", source, "visibility")
            current(source, child)
            extra = literal(source, child["name"], child["text"])
            require_label(extra, "literal", source, "missing-text")
            require_label(not value or extra == value, "conflict", source, "name-mismatch")
            value = extra
        if marker:
            before, after = (part.strip() for part in text.split("\ufffc"))
            if before or after:
                # The marker stands for the checkbox. The remaining text
                # corroborates the static leaf or the wrapper's own Name.
                require_label(value, "conflict", source, "missing-text")
                child_before_control = bool(others and others[0]["path"][-1] < row["path"][-1])
                expected = (value, "") if child_before_control else ("", value)
                require_label((before, after) == expected, "conflict", source, "name-mismatch")
        count = target.childCount
        _require(type(count) is int and 0 <= count <= 480, "native-limit")
        require_label(count == len(direct), "conflict", source, "child-count")

        require_label(value, "literal", source, "missing-text")
        require_label(not row["name"] or row["name"] == value, "conflict", source, "name-mismatch")
        return value, label["path"]

    def scan(node, path, ancestors):
        _require(len(path) <= 30 and len(rows) < 2400 and monotonic() < deadline, "native-limit")
        owned(node)
        _require(all(node != ancestor for ancestor in ancestors), "native-read")
        role = node.getRoleName().lower()
        _require(re.fullmatch(r"[a-z0-9 -]{1,64}", role), "native-read")
        state = node.getState()
        states = {flag for flag in _STATES if hasattr(library, f"STATE_{flag}")
                  and state.contains(getattr(library, f"STATE_{flag}"))}
        _require("DEFUNCT" not in states, "native-change")
        name = _bounded_text(node.name or "")
        interfaces = node.get_interfaces()
        _require(len(interfaces) <= 32, "native-read")
        rect = None
        if "SHOWING" in states and "Component" in interfaces:
            extents = node.queryComponent().getExtents(library.DESKTOP_COORDS)
            rect = (extents.x, extents.y, extents.width, extents.height)
            _require(all(type(value) is int and abs(value) <= 2**31 for value in rect), "native-read")
        content = _node_text(node, role, interfaces, states)
        related = label_target(source_class(role), node)
        row = dict(path=path, role=role, name=name, text=content, states=states, identity=node,
                   rect=rect, labelled_by=None, xml_roles=_xml_roles(node))
        rows.append(row)
        by_path[path] = row
        if path:
            children.setdefault(path[:-1], []).append(row)
        if related is not None:
            label_targets.append((row, related))
        count = node.childCount
        _require(type(count) is int and 0 <= count <= 480, "native-limit")
        for index in range(count):
            scan(node[index], path + (index,), (*ancestors, node))
        after = node.childCount
        _require(type(after) is int and 0 <= after <= 480, "native-limit")
        _require(after == count, "native-change")

    scan(frame, (), ())
    for row, related in label_targets:
        row["labelled_by"], row["label_path"] = resolve_label(source_class(row["role"]), row, related)
    _require(monotonic() < deadline, "native-limit")
    return rows


@_closed("native-read")
def _installed_tree(pid: int, belongs: Callable[[int], bool]) -> list[AccessibleRow] | None:
    import pyatspi
    from gi.repository import Atspi

    # Limit a single blocking bus call as well as the frame walk, while the
    # isolated session supervisor retains its independent visit deadline.
    Atspi.set_timeout(1500, 1500)
    desktop = pyatspi.Registry.getDesktop(0)
    desktop_count = desktop.childCount
    _require(type(desktop_count) is int and 0 <= desktop_count <= 48, "native-limit")
    apps = [node for node in desktop if node is not None and node.get_process_id() == pid]
    _require(len(apps) <= 1, "native-owner")
    after = desktop.childCount
    _require(type(after) is int and 0 <= after <= 48, "native-limit")
    _require(after == desktop_count, "native-change")
    if not apps:
        return None
    app, = apps
    app_count = app.childCount
    _require(type(app_count) is int and 0 <= app_count <= 16, "native-limit")
    frames = []
    for node in app:
        _require(node is not None and belongs(node.get_process_id()), "native-owner")
        if node.getRoleName().lower() in ("frame", "window"):
            frames.append(node)
    if frames:
        _require(len(frames) == 1 and frames[0].name == _TITLE, "native-owner")
    rows = _native_rows(frames[0], pyatspi, belongs) if frames else None
    after = app.childCount
    _require(type(after) is int and 0 <= after <= 16, "native-limit")
    _require(after == app_count, "native-change")
    return rows


class InstalledWindow:
    @_closed("process")
    def __init__(self, process, image: Path, binary_sha256: str):
        self._process = process
        self._pid = process.pid
        self._uid = os.getuid()
        _require(self._uid == os.geteuid() and self._uid != 0 and type(self._pid) is int and self._pid > 1, "process")
        self._image = _installed_image(image, binary_sha256)
        self._stamp = _process_stamp(self._pid)
        _require(self._stamp.parent == os.getpid() and self._stamp.uid == self._uid
                 and self._stamp.group == self._stamp.session == self._pid, "process")
        self._xid: int | None = None
        self._descendants: dict[int, _ClientProcess] = {}
        self._guard_process()

    def _guard_process(self):
        _require(self._process.poll() is None and _process_stamp(self._pid) == self._stamp, "process")
        _require(_current_image(self._pid) == self._image, "image")

    def _belongs(self, pid: int) -> bool:
        seen = set()
        while pid > 1 and len(seen) < 64 and pid not in seen:
            seen.add(pid)
            try:
                stamp = _process_stamp(pid)
            except (FileNotFoundError, ProcessLookupError):
                return False
            if stamp.uid != self._uid:
                return False
            if pid == self._pid:
                return stamp == self._stamp
            pid = stamp.parent
        return False

    def _record_descendants(self):
        pending = [self._pid]
        seen = set()
        while pending:
            pid = pending.pop()
            _require(pid not in seen and len(seen) < 128, "process")
            seen.add(pid)
            try:
                stamp = _process_stamp(pid)
                if pid != self._pid:
                    _require(stamp.uid == self._uid, "process")
                    _require(pid in self._descendants or len(self._descendants) < 127, "process")
                    _require(self._descendants.get(pid, stamp) == stamp, "process")
                    self._descendants[pid] = stamp
                pending.extend(_children(pid))
            except (FileNotFoundError, ProcessLookupError):
                _require(pid != self._pid, "process")

    def _foreground(self) -> int:
        raw = _command("xdotool", "getactivewindow").strip()
        _require(re.fullmatch(rb"[0-9]{1,10}", raw), "foreground")
        return int(raw)

    def _guard(self):
        self._guard_process()
        _require(self._xid is not None and _owned_xid(_command("wmctrl", "-lp"), self._pid) == self._xid, "window")
        _require(self._foreground() == self._xid, "foreground")
        self._record_descendants()

    def _geometry(self) -> tuple[int, int, int, int]:
        _require(self._xid is not None, "geometry")
        return _client_box(_command("xwininfo", "-id", hex(self._xid)))

    @_closed("window")
    def ready(self):
        _require(self._xid is None, "window")

        def obtain_window():
            self._guard_process()
            return _owned_xid(_command("wmctrl", "-lp"), self._pid, allow_missing=True)

        self._xid = _wait(obtain_window, 25, "window")
        _command("wmctrl", "-ia", hex(self._xid))
        _wait(lambda: self._foreground() == self._xid, 4, "foreground")
        self._guard()
        if self._geometry()[2:] != _CLIENT_SIZE:
            _command("wmctrl", "-ir", hex(self._xid), "-e", "0,30,30,960,700")
            _wait(lambda: self._geometry()[2:] == _CLIENT_SIZE, 4, "geometry")
        deadline = monotonic() + 12
        reason = "native-missing"
        while True:
            try:
                rows = self._read_frame()
            except NativeReadFailure as error:
                if not error.transition:
                    raise JourneyFailure(f"ready-{error.reason}") from None
                reason = error.reason
            else:
                reason = "native-limit" if rows else "native-missing"
                if rows and monotonic() < deadline:
                    return
            remaining = deadline - monotonic()
            if remaining <= 0:
                raise JourneyFailure(f"ready-{reason}")
            sleep(min(0.06, remaining))
            if monotonic() >= deadline:
                raise JourneyFailure(f"ready-{reason}")

    @_closed("geometry")
    def client(self) -> tuple[int, int, int, int]:
        self._guard()
        box = self._geometry()
        _require(box[2:] == _CLIENT_SIZE, "geometry")
        self._guard()
        return box

    @_closed("native-read")
    def _read_frame(self) -> list[AccessibleRow] | None:
        self._guard()
        try:
            return _installed_tree(self._pid, self._belongs)
        finally:
            self._guard()

    def snapshot(self) -> list[AccessibleRow]:
        rows = self._read_frame()
        _require(rows, "native-missing")
        return rows

    @_closed("native-owner")
    def keyboard_owner(self) -> bool:
        self._guard()
        _require(self._geometry()[2:] == _CLIENT_SIZE, "geometry")
        focused = _command("xdotool", "getwindowfocus", "-f").strip()
        self._guard()
        return bool(re.fullmatch(rb"[0-9]{1,10}", focused)) and int(focused) == self._xid

    @staticmethod
    def _tab_boundary(check: Callable[[], object], operation: str):
        try:
            return check()
        except CommandFailure as error:
            if error.operation == "active":
                raise CommandFailure(operation, error.outcome) from None
            raise

    @_closed("native-owner")
    def keyboard_entry_tab(self, before_input: Callable[[], None]) -> None:
        _require(self._tab_boundary(self.keyboard_owner, "active-before-tab"), "native-owner")
        before_input()
        _command("xdotool", "key", "--clearmodifiers", "Tab")
        self._tab_boundary(self._guard, "active-after-tab")

    @_closed("input")
    def key(self, key: str) -> None:
        _require(key in _KEYS, "input")
        if key == "Tab":
            self._tab_boundary(self._guard, "active-before-tab")
        else:
            self._guard()
        _command("xdotool", "key", "--clearmodifiers", key)
        if key == "Tab":
            self._tab_boundary(self._guard, "active-after-tab")
        else:
            self._guard()

    @_closed("input")
    def type_text(self, value: str) -> None:
        _require(isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 ]{0,199}", value), "input")
        self._guard()
        _command("xdotool", "type", "--clearmodifiers", "--delay", "8", "--", value)
        self._guard()

    @_closed("retirement")
    def close(self) -> None:
        self._guard()
        _command("wmctrl", "-ic", hex(self._xid))
        _require(self._process.wait(timeout=12) == 0, "retirement")

        def retired():
            if _owned_xid(_command("wmctrl", "-lp"), self._pid, allow_missing=True) is not None:
                return False
            try:
                os.killpg(self._pid, 0)
            except ProcessLookupError:
                pass
            else:
                return False
            for pid, original in self._descendants.items():
                try:
                    current = _process_stamp(pid)
                except (FileNotFoundError, ProcessLookupError):
                    continue
                if current.start == original.start and current.uid == original.uid:
                    return False
            return True

        _wait(retired, 8, "retirement")
