"""Drive ordinary Kareero controls on an owned Linux accessibility display."""

from collections import deque
import os
from pathlib import Path
import re
import subprocess as sp
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi as AX, GLib

from evidence import ALIAS, FACT, FACT_SOURCE, FIXTURE, GOAL, INSTRUCTION, OBSERVED, PORT, PROVIDER, TERMS, TITLE, file_sha


class ChangingTree(Exception):
    pass


def command(*args):
    return sp.check_output(args, timeout=4, text=True, stderr=sp.DEVNULL).strip()


def until(probe, seconds=18):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            result = probe()
            if result is not None and result is not False:
                return result
        except (ChangingTree, GLib.Error, sp.CalledProcessError, sp.TimeoutExpired, FileNotFoundError):
            pass
        time.sleep(0.16)
    raise RuntimeError("observation unavailable")


def window_ids():
    return re.findall(r"0x[0-9a-fA-F]+", command("xprop", "-root", "_NET_CLIENT_LIST"))


def children(node):
    count = node.get_child_count()
    if count == -1:
        raise ChangingTree()
    assert 0 <= count <= 300
    for index in range(count):
        child = node.get_child_at_index(index)
        if child is None:
            raise ChangingTree()
        yield child


def census(root):
    queue = deque([root])
    seen = []
    while queue:
        assert len(seen) < 1400
        node = queue.popleft()
        seen.append(node)
        queue.extend(children(node))
    return seen


def label(node, expected):
    def matches(value):
        return expected(value or "") if callable(expected) else value == expected

    if matches(node.get_name()):
        return True
    if node.get_role() in (AX.Role.ENTRY, AX.Role.TEXT, AX.Role.PASSWORD_TEXT):
        return False
    iface = node.get_text_iface()
    if iface is None:
        return False
    count = iface.get_character_count()
    return 0 < count <= 4096 and matches(AX.Text.get_text(iface, 0, count).strip())


class Desktop:
    def __init__(self, launcher, executable, elf_sha):
        self.xid = None
        self.executable = executable
        self.elf_sha = elf_sha
        self.child = sp.Popen([launcher], stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL)

    def bind(self):
        def window():
            assert self.child.poll() is None
            matches = [xid for xid in window_ids()
                       if command("xdotool", "getwindowpid", xid) == str(self.child.pid)]
            assert len(matches) <= 1
            return str(int(matches[0], 16)) if matches else None

        self.xid = until(window, 35)
        command("xdotool", "windowactivate", "--sync", self.xid)
        self.prove()
        exe = Path(f"/proc/{self.child.pid}/exe")
        assert exe.resolve(strict=True) == self.executable and file_sha(exe) == self.elf_sha

    def prove(self):
        assert self.xid is not None and self.child.poll() is None
        assert command("xdotool", "getwindowpid", self.xid) == str(self.child.pid)
        assert "Map State: IsViewable" in command("xwininfo", "-id", self.xid)
        assert os.stat(f"/proc/{self.child.pid}/ns/net").st_ino == os.stat("/proc/self/ns/net").st_ino
        assert command("xdotool", "getactivewindow") == self.xid

    def client_bounds(self):
        state = command("xwininfo", "-id", self.xid)
        assert "Map State: IsViewable" in state
        values = []
        for field in ("Absolute upper-left X", "Absolute upper-left Y", "Width", "Height"):
            [value] = re.findall(r"^\s*" + field + r":\s*(-?\d+)\s*$", state, re.MULTILINE)
            values.append(int(value))
        return tuple(values)

    def nodes(self):
        desktop = AX.get_desktop(0)
        apps = [node for node in children(desktop) if node.get_process_id() == self.child.pid]
        assert len(apps) <= 1
        return census(apps[0]) if apps else []

    def node(self, expected, roles=None, *, enabled=False, within=None, accepts=None, seconds=18):
        def sample():
            nodes = self.nodes()
            if within:
                sections = [node for node in nodes if node.get_name() == within and node.get_role() in
                            (AX.Role.SECTION, AX.Role.PANEL, AX.Role.LANDMARK, AX.Role.ARTICLE)]
                if not sections:
                    heads = [node for node in nodes if node.get_role() == AX.Role.HEADING
                             and node.get_name() == within]
                    sections = [head.get_parent() for head in heads]
                assert len(sections) <= 1
                nodes = census(sections[0]) if sections else []
            hits = []
            for node in nodes:
                if ((roles is None or node.get_role() in roles) and label(node, expected)
                        and node.get_state_set().contains(AX.StateType.VISIBLE)
                        and (not enabled or node.get_state_set().contains(AX.StateType.SENSITIVE))):
                    hits.append(node)
            if roles is not None:
                assert len(hits) <= 1
            return hits[0] if hits and (accepts is None or accepts(hits[0])) else None

        return until(sample, seconds)

    def point(self, node):
        component = node.get_component_iface()
        assert component is not None
        rect = component.get_extents(AX.CoordType.SCREEN)
        x, y = rect.x + rect.width // 2, rect.y + rect.height // 2
        left, top, width, height = self.client_bounds()
        if not (node.get_state_set().contains(AX.StateType.SHOWING) and rect.width > 0
                and rect.height > 0 and 0 < x < 1280 and 0 < y < 900
                and left <= x < left + width and top <= y < top + height):
            return None
        return str(x), str(y)

    def see(self, expected, roles=None):
        target = self.node(expected, roles)
        if not self.point(target):
            assert target.get_component_iface().scroll_to(AX.ScrollType.TOP_EDGE)
            until(lambda: self.point(self.node(expected, roles, seconds=2)), 5)
        self.prove()

    def click(self, expected, roles=(AX.Role.PUSH_BUTTON,), *, within=None):
        target = self.node(expected, roles, enabled=True, within=within)
        if not self.point(target):
            assert target.get_component_iface().scroll_to(AX.ScrollType.TOP_EDGE)
        point = until(lambda: self.point(self.node(expected, roles, enabled=True, within=within, seconds=2)), 5)
        self.prove()
        command("xdotool", "mousemove", "--sync", *point)
        target = self.node(expected, roles, enabled=True, within=within)
        assert self.point(target) == point
        self.prove()
        command("xdotool", "click", "1")

    def key(self, *keys):
        self.prove()
        command("xdotool", "key", "--clearmodifiers", *keys)

    def type(self, name, value):
        roles = (AX.Role.ENTRY, AX.Role.TEXT, AX.Role.SPIN_BUTTON)
        target = self.node(name, roles, enabled=True)
        assert target.get_component_iface().grab_focus()

        def focused(node):
            return node.get_state_set().contains(AX.StateType.FOCUSED)

        def entered(node):
            iface = node.get_text_iface()
            return (iface is not None and iface.get_character_count() == len(value)
                    and AX.Text.get_text(iface, 0, len(value)) == value)

        self.node(name, roles, enabled=True, accepts=focused)
        self.key("ctrl+a")
        self.node(name, roles, enabled=True, accepts=focused)
        self.prove()
        command("xdotool", "type", "--clearmodifiers", "--delay", "2", value)
        self.node(name, roles, accepts=entered)

    def choose_only(self, name, option):
        target = self.node(name, (AX.Role.COMBO_BOX,), enabled=True)
        assert target.get_component_iface().grab_focus()
        self.key("space")
        self.node(option, (AX.Role.MENU_ITEM, AX.Role.LIST_ITEM))
        self.key("Home", "Down", "Return")

    def close(self):
        self.key("alt+F4")
        assert self.child.wait(timeout=15) == 0
        assert self.xid not in [str(int(xid, 16)) for xid in window_ids()]

    def reclaim(self):
        if self.child.poll() is None:
            self.child.terminate()
            try:
                self.child.wait(timeout=8)
            except sp.TimeoutExpired:
                self.child.kill()
                self.child.wait(timeout=4)


class GuidedScene:
    def __init__(self, window, phase):
        self.ui = window
        self.phase = phase

    def bind_fixture(self):
        window = self.ui
        self.phase("GOAL_OPEN")
        window.node("Today", (AX.Role.HEADING,))
        window.click("Create a goal")
        self.phase("GOAL_TITLE")
        window.type("Goal title", GOAL)
        self.phase("GOAL_SAVE")
        window.click("Save goal")
        self.phase("GOAL_READBACK")
        window.node("Open goal", (AX.Role.PUSH_BUTTON,))
        self.phase("FACT_OPEN")
        window.click("Today")
        window.click("Career profile")
        window.click("Add a fact")
        self.phase("FACT_CONTRIBUTION")
        window.type("What did you do?", FACT)
        self.phase("FACT_SOURCE")
        window.type("Source reference", FACT_SOURCE)
        self.phase("FACT_REVIEW")
        window.click("Review fact")
        window.see(FACT)
        window.see(f"Source reference: {FACT_SOURCE}")
        self.phase("FACT_CONFIRM")
        window.click("Confirm and save")
        self.phase("FACT_READBACK")
        window.node("Career profile", (AX.Role.HEADING,))
        window.see(FACT)
        self.phase("LINK_OPEN")
        window.click("Today")
        window.click("Browser inbox")
        self.phase("LINK_LISTING")
        window.see(TITLE, (AX.Role.HEADING,))
        for value in ("Odoo recruitment", OBSERVED, FIXTURE["source"]["originalUrl"]):
            window.see(value)
        self.phase("LINK_SELECT")
        window.click("Choose a goal")
        window.choose_only("Saved goal", GOAL)
        self.phase("LINK_SAVE")
        window.click("Link to selected goal")
        self.phase("LINK_READBACK")
        window.see(f"Linked to {GOAL} on this device.")

    def configure(self):
        window = self.ui
        self.phase("LOCAL_OPEN")
        window.click("Settings")
        window.click("Connections")
        self.phase("LOCAL_SETUP")
        window.click("Set up Local AI model", within="Local AI model")
        self.phase("LOCAL_PORT")
        window.type("Local server port", str(PORT))
        self.phase("LOCAL_MODELS")
        window.click("Find available models Local AI model", within="Local AI model")
        window.click(lambda value: value.startswith("Use ") and value.endswith(f" ({ALIAS})"))
        self.phase("LOCAL_SAVE")
        window.click("Continue Local AI model", within="Local AI model")
        self.phase("LOCAL_READBACK")
        window.node("Connection configured.")
        window.see(f"Destination: http://127.0.0.1:{PORT}")

    def open_session(self):
        self.ui.click("Today")
        self.ui.click("Open goal")
        self.ui.see(GOAL, (AX.Role.HEADING,))
        self.ui.click("Open agent session")
        self.ui.node("Agent session", (AX.Role.HEADING,))

    def submit(self):
        window = self.ui
        self.phase("REVIEW_INSTRUCTION")
        window.type("Instruction for this goal", INSTRUCTION)
        self.phase("REVIEW_MODEL")
        window.choose_only("Model connection", lambda value: ALIAS in value and value.endswith(f"127.0.0.1:{PORT}"))
        self.phase("REVIEW_TERMS")
        window.click("Search saved vacancies before asking the model", (AX.Role.CHECK_BOX,))
        window.type("Search terms", TERMS)
        self.phase("REVIEW_BIND")
        window.click("Review model request")
        for value in ("This request goes to the local model on this device.", "Search saved vacancies for this goal",
                      INSTRUCTION, TERMS, f"127.0.0.1:{PORT}", ALIAS):
            window.see(value)
        self.phase("ASK")
        window.click("Ask the agent")

    def observe(self, reply):
        self.ui.node("Conversation", (AX.Role.HEADING,))
        self.ui.see(f"Saved vacancies matched: 1. Included in the bounded result: {TITLE}.")
        if reply:
            self.ui.see(reply)
        self.ui.see(TITLE, (AX.Role.HEADING,))
        self.ui.see(PROVIDER)
        self.ui.see(OBSERVED)
