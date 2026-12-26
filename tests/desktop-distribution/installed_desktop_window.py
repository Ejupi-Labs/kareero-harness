"""Drive an installed Kareero window using physical keys and its accessibility tree."""

from hashlib import sha256
from contextlib import contextmanager
import os
from pathlib import Path
import re
import signal
import subprocess
import time
from installed_packet_question import QUESTION, answers, field_candidates, field_choices, field_reason, form_name, owns_keyboard, reach_answer, reach_field
from installed_form_reader import fresh_snapshot

import pyatspi
from gi.repository import GLib

from installed_inbox_check import CheckFailure, require


def sha(data):
    return sha256(data).hexdigest()


BUTTONS = ("push button", "button")
ENTRIES = ("entry", "text")
SELECTS = ("combo box", "list box")
DISCLOSURES = BUTTONS + ("toggle button", "disclosure triangle", "summary", "section", "details")
CHECKBOXES = ("check box",)
VISIBLE_TEXT_ROLES = {
    "paragraph", "label", "heading", "text", "static", "status bar", "alert",
    "button", "push button", "entry", "check box", "list item", "description term",
    "description value", "section-text", "combo box", "toggle button",
}
STATES = ("FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED",
          "CHECKED", "EDITABLE", "SELECTED", "EXPANDED", "COLLAPSED")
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


def get_text(node):
    try:
        text = node.queryText()
        return normalize(text.getText(0, min(text.characterCount, 14000)))
    except ACCESS_ERRORS:
        return ""


def related_text(node, depth=0):
    if depth > 3:
        return ""
    values = [node.name or "", get_text(node)]
    for index in range(min(node.childCount, 16)):
        values.append(related_text(node.getChildAtIndex(index), depth + 1))
    return normalize(" ".join(dict.fromkeys(value for value in values if value)))


def relations(node, kind):
    values = []
    try:
        for relation in node.getRelationSet():
            if relation.getRelationType() != kind:
                continue
            for index in range(min(relation.getNTargets(), 12)):
                target = relation.getTarget(index)
                values.append(related_text(target))
    except ACCESS_ERRORS:
        pass
    return normalize(" ".join(values))


def selection_text(node, depth=0):
    if depth > 3:
        return set()
    selected = set()
    try:
        if node.getState().contains(pyatspi.STATE_SELECTED):
            value = normalize(node.name or get_text(node))
            if value:
                selected.add(value)
        selection = node.querySelection()
        for index in range(min(selection.nSelectedChildren, 12)):
            child = selection.getSelectedChild(index)
            value = normalize(child.name or get_text(child))
            if value:
                selected.add(value)
    except ACCESS_ERRORS:
        pass
    try:
        for index in range(min(node.childCount, 16)):
            selected.update(selection_text(node.getChildAtIndex(index), depth + 1))
    except ACCESS_ERRORS:
        pass
    return selected


def describe(node):
    role = node.getRoleName()
    name = form_name(node, role, ENTRIES + CHECKBOXES)
    state = node.getState()
    if role == "section" and node.childCount == 0:
        role = "section-text"
    result = {"name": normalize(name), "role": role,
              "text": get_text(node), "states": {name for name in STATES
                if getattr(pyatspi, "STATE_" + name, None) is not None
                and state.contains(getattr(pyatspi, "STATE_" + name))}}
    if role in BUTTONS and result["name"] == "From your browser, 1 linked":
        result["native_button"] = node
    result["selected"] = selection_text(node) if role in SELECTS else ()
    if role in ENTRIES and "EDITABLE" in result["states"]:
        result["labelled_by"] = relations(node, pyatspi.RELATION_LABELLED_BY)
        result["name"] = result["name"] or result["labelled_by"]
    elif not result["name"] and role in BUTTONS + ENTRIES + CHECKBOXES + SELECTS:
        result["name"] = relations(node, pyatspi.RELATION_LABELLED_BY)
    if result["role"] in VISIBLE_TEXT_ROLES or result["role"] in DISCLOSURES or "FOCUSED" in result["states"]:
        try:
            rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
            result["rect"] = (rect.x, rect.y, rect.width, rect.height)
        except ACCESS_ERRORS:
            result["rect"] = None
        try:
            result["description"] = normalize((node.description or "") + " " + relations(node, pyatspi.RELATION_DESCRIBED_BY))
        except ACCESS_ERRORS:
            result["description"] = ""
    return result


def accessibility(pid):
    records = []
    visited = 0

    def walk(node, depth):
        nonlocal visited
        visited += 1
        require(visited <= 2200 and depth <= 55, "accessibility-unavailable")
        try:
            records.append(describe(node))
            for index in range(node.childCount):
                walk(node.getChildAtIndex(index), depth + 1)
        except ACCESS_ERRORS:
            return

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for index in range(desktop.childCount):
            child = desktop.getChildAtIndex(index)
            if belongs(child.get_process_id(), pid):
                walk(child, 0)
    except ACCESS_ERRORS:
        return []
    return records


def matches(name, expected):
    return name == expected if isinstance(expected, str) else expected.fullmatch(name) is not None


def controls(tree, name, roles):
    if roles == ENTRIES and name == QUESTION:
        return answers(tree, roles)
    found = [node for node in tree if matches(node["name"], name) and node["role"] in roles
             and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]]
    if roles == DISCLOSURES:
        # WebKit can expose a native summary as an unnamed role. Only these
        # exact summaries are eligible. Tab must still reach a unique, visible
        # control and opening it must reveal the corresponding saved evidence.
        if name in ("From your browser, 1 linked", "From your browser, 2 linked", "Local capture receipt",
                    "Original listing", "Evidence used in this version",
                    "From your browser, No browser listings linked to this goal."):
            found.extend(node for node in tree if node["role"] == "unknown"
                         and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]
                         and {"FOCUSABLE", "FOCUSED"} & node["states"]
                         and (node["name"] or node["text"].removeprefix("\ufffc")) == name)
        focusable = [node for node in found if {"FOCUSABLE", "FOCUSED"} & node["states"]]
        if focusable:
            return focusable
    return found


def unique_control(tree, name, roles, reason="control-unavailable"):
    found = controls(tree, name, roles)
    require(len(found) == 1, reason)
    return found[0]


def in_view(node, viewport):
    rect = node.get("rect")
    if not rect or rect[2] <= 0 or rect[3] <= 0 or not {"VISIBLE", "SHOWING"} <= node["states"]:
        return False
    left, top, width, height = viewport
    x, y, w, h = rect
    return left - 1 <= x and top - 1 <= y and x + w <= left + width + 1 and y + h <= top + height + 1


def text_values(node):
    return {value for value in (node["name"], node["text"]) if value}


def visible_text(tree, viewport):
    values = []
    for node in tree:
        if node["role"] in VISIBLE_TEXT_ROLES and in_view(node, viewport):
            values.append(node["name"])
            if node["text"] != node["name"]:
                values.append(node["text"])
    return normalize(" ".join(values))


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
        process = subprocess.Popen([self.launcher], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        app = None
        try:
            generation = process_start(process.pid)
            require((process.pid, generation) not in self.past_processes, "window-identity")
            self.past_processes.add((process.pid, generation))
            app = Window(process, generation, self.image, self.digest)
            app.ready()
            yield app
            require(app.closed, "window-close")
        finally:
            if not app or not app.closed:
                force_group(process)


class Window:
    def __init__(self, process, generation, image, digest):
        self.process, self.generation, self.image, self.digest = process, generation, image, digest
        self.window = None
        self.viewport = None
        self.descendants = set()
        self.closed = False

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
                    self.descendants.update(owned_descendants(self.process.pid))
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

    def snapshot(self):
        self.active()
        self.descendants.update(owned_descendants(self.process.pid))
        if getattr(self, "_form_observation", False):
            return fresh_snapshot(self, require, "capture-packet-form-reader")
        tree = accessibility(self.process.pid)
        self.active()
        return tree

    def wait(self, predicate, reason="control-unavailable", seconds=15):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            tree = self.snapshot()
            if tree and predicate(tree):
                return tree
            time.sleep(0.10)
        raise CheckFailure(reason)

    def expect(self, name, roles=BUTTONS, reason="control-unavailable"):
        tree = self.wait(lambda rows: bool(controls(rows, name, roles)), reason)
        return unique_control(tree, name, roles, reason)

    def key(self, key, reason="control-unavailable", *, before_dispatch=None):
        self.active()
        if before_dispatch is not None:
            before_dispatch()
        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)

    def visible(self, node, reason="control-unavailable"):
        require(in_view(node, self.client()), reason)

    def focus(self, name, roles=BUTTONS, reason="control-unavailable"):
        form = field_reason(reason)
        if form:
            if name == QUESTION and roles == ENTRIES:
                return reach_answer(self, roles, form, require)
            return reach_field(self, name, roles, form, require)
        self.expect(name, roles, reason)
        deadline = time.monotonic() + 28
        for _ in range(90):
            require(time.monotonic() < deadline, reason)
            selected = controls(self.snapshot(), name, roles)
            require(len(selected) <= 1, reason)
            if selected and "FOCUSED" in selected[0]["states"]:
                return self.focused_in_view(name, roles, reason)
            self.key("Tab", reason)
            time.sleep(0.06)
        raise CheckFailure(reason)

    def focused_in_view(self, name, roles, reason, checked=False, value=None):
        form = any(reason.startswith(prefix) for prefix in ("first-fact-field-", "packet-fact-", "capture-fact-", "packet-motivation-",
                    "capture-packet-motivation-", "capture-packet-approval-", "packet-cv-wording-",
                    "packet-letter-wording-", "capture-packet-wording-"))
        def choices(rows):
            return field_choices(rows, name, roles) if form else controls(rows, name, roles)

        def ready(rows):
            selected = choices(rows)
            if len(selected) != 1:
                return False
            node = selected[0]
            return ("FOCUSED" in node["states"] and (not checked or "CHECKED" in node["states"])
                    and (value is None or node["text"] == normalize(value))
                    and (not form or (len(field_candidates(rows, name)) == 1
                         and owns_keyboard(rows, node)))
                    and in_view(node, self.client()))

        rows = self.wait(ready, reason, seconds=4 if form else 2)
        require(ready(rows), reason)
        return choices(rows)[0]

    def click(self, name, reason="control-unavailable", roles=BUTTONS):
        self.focus(name, roles, reason)
        self.key("Return", reason)

    def return_focus(self, name):
        tree = self.wait(lambda rows: any("FOCUSED" in node["states"]
                                         for node in controls(rows, name, BUTTONS)), "return-focus")
        node = unique_control(tree, name, BUTTONS, "return-focus")
        require("FOCUSED" in node["states"], "return-focus")
        self.focused_in_view(name, BUTTONS, "return-focus")

    def type(self, name, value, reason="control-unavailable"):
        self.focus(name, ENTRIES, reason)
        form = field_reason(reason)
        entry = form + "-entry" if form else reason
        self.key("ctrl+a", entry)
        if form:
            self.focused_in_view(name, ENTRIES, entry)
        self.active()
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "8", value, reason=entry)
        if form:
            self.focused_in_view(name, ENTRIES, form + "-readback", value=value)
        else:
            self.wait(lambda rows: any("FOCUSED" in node["states"] and node["text"] == normalize(value)
                                       for node in controls(rows, name, ENTRIES)), reason)

    def toggle(self, name, reason):
        node = self.focus(name, CHECKBOXES, reason)
        form = field_reason(reason)
        if form:
            require("CHECKED" not in node["states"], form + "-already-selected")
            self.key("space", form + "-key")
            self.focused_in_view(name, CHECKBOXES, form + "-readback", checked=True)
            return
        if "CHECKED" not in node["states"]:
            self.key("space", reason)
        self.focused_in_view(name, CHECKBOXES, reason, checked=True)

    def disclose(self, name, reason):
        node = self.focus(name, DISCLOSURES, reason)
        if "EXPANDED" not in node["states"]:
            self.key("Return", reason)

    def select_first(self, name, expected, reason):
        node = self.focus(name, SELECTS, reason)
        if expected not in node["selected"]:
            self.key("Home", reason)
        # WebKit's native select may not report the active option through AT-SPI.
        # The subsequent findings verify both selected values and the match.
        current = self.focus(name, SELECTS, reason)
        if current["selected"]:
            require(expected in current["selected"], reason)

    def wheel(self, direction, count, reason):
        self.active()
        left, top, _, height = self.client()
        # The document's left padding lies outside inputs and native select controls.
        input_command("xdotool", "mousemove", str(left + 8), str(top + height // 2),
                      "click", "--repeat", str(count), str(direction), reason=reason)

    def scan(self, collect, done, reason, incomplete_reason=None):
        deadline = time.monotonic() + 24
        # Sweep from the current view, then the document top, then down. Each
        # observation uses the active installed window and its current client bounds.
        for phase in range(3):
            passes = (1, 1, 22)[phase]
            if phase == 1:
                self.wheel(4, 36, reason)
                time.sleep(0.17)
            for _ in range(passes):
                if not time.monotonic() < deadline:
                    raise CheckFailure(incomplete_reason() if incomplete_reason else reason)
                tree = self.snapshot()
                if tree:
                    collect(tree, self.client())
                    if done():
                        return
                if phase == 2:
                    self.wheel(5, 2, reason)
                    time.sleep(0.13)
        raise CheckFailure(incomplete_reason() if incomplete_reason else reason)

    def observe(self, *values, reason, missing_reasons=()):
        seen = set()

        def collect(tree, viewport):
            text = visible_text(tree, viewport)
            seen.update(value for value in values if value in text)

        def incomplete_reason():
            return next((failure for value, failure in missing_reasons if value not in seen), reason)

        self.scan(collect, lambda: len(seen) == len(set(values)), reason,
                  incomplete_reason if missing_reasons else None)

    def close(self, *, qualified=False):
        def failure(reason):
            return reason if qualified else "window-close"

        def image_matches():
            try:
                return sha(self.image.read_bytes()) == self.digest
            except OSError:
                if qualified:
                    return False
                raise

        require(not self.closed, "window-identity" if qualified else "window-close")
        if qualified:
            self.active()
            require(image_matches(), "window-close-image")
        self.descendants.update(owned_descendants(self.process.pid))
        self.key("Alt+F4")
        try:
            require(self.process.wait(timeout=18) == 0, failure("window-close-exit"))
        except subprocess.TimeoutExpired:
            raise CheckFailure(failure("window-close-timeout")) from None
        deadline = time.monotonic() + 8
        while (not group_gone(self.process.pid) or not descendants_gone(self.descendants)) and time.monotonic() < deadline:
            time.sleep(0.1)
        require(group_gone(self.process.pid), failure("window-close-group"))
        require(descendants_gone(self.descendants), failure("window-close-descendants"))
        require(image_matches(), failure("window-close-image"))
        self.closed = True
