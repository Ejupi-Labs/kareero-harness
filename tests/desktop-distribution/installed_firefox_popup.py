"""Observe one installed Firefox delivery using native UI and physical input."""

from datetime import datetime
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

import pyatspi

from installed_desktop_window import (
    ACCESS_ERRORS, BUTTONS, belongs, descendants_gone, force_group, get_text,
    group_gone, in_view, input_command, normalize, owned_descendants, process_start,
)
from installed_inbox_check import CheckFailure, FIREFOX_STEPS, require


URL = "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"
TITLE = "Research Associate, Materials"
EMPLOYER = "Linden Field Lab"
SOURCE = "Odoo Recruitment · Job 1"
EXCERPT = "Study sample materials. Record observations in a shared notebook. This is a fictional local listing."
ADDON = "Kareero Listing Inbox"
POPUP = "Kareero listing preview"
DEBUG = "Debugging - Runtime / this-firefox"
DEBUG_URL = "about:debugging#/runtime/this-firefox"
RECEIPT = "This send reached Kareero on this device. Open Browser inbox in Kareero."
DESTINATION = "To Browser inbox on this device."
NO_APPLICATION = "No application will be sent."
UPGRADE_WARNING = "Saving upgrades the inbox. Older Kareero can’t open it."
LOCAL_ALLOWED = "Local delivery is allowed."
STAMP = re.compile(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z) \(UTC\)")
STATES = ("FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED", "SELECTED")
BUTTON_ROLES = BUTTONS + ("toggle button",)
VISIBLE = {"VISIBLE", "SHOWING"}
ENABLED = {"VISIBLE", "ENABLED", "SENSITIVE"}
FILE_TITLES = ("Select Manifest File or Package (.xpi)", "Open File", "Open")


def same_name(actual, expected):
    return actual == expected if isinstance(expected, str) else expected.fullmatch(actual) is not None


def window_rows():
    rows = input_command("wmctrl", "-lp", reason="firefox-window-identity")
    return [row.split(None, 4) for row in rows.splitlines() if len(row.split(None, 4)) == 5]


def firefox_tree(pid):
    """Keep the document and native ancestry: browser page text cannot prove a popup claim."""
    records = []
    visited = 0

    def walk(node, ancestors):
        nonlocal visited
        visited += 1
        require(visited <= 2200 and len(ancestors) <= 55, "firefox-accessibility")
        try:
            role, name = node.getRoleName(), normalize(node.name or "")
            state = node.getState()
            row = {"role": role, "name": name, "ancestors": ancestors,
                   "states": {key for key in STATES if state.contains(getattr(pyatspi, "STATE_" + key))}}
            if role in ("frame", "dialog", "document web") and not VISIBLE <= row["states"]:
                return
            if "VISIBLE" in row["states"]:
                try:
                    rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
                    row["rect"] = (rect.x, rect.y, rect.width, rect.height)
                except ACCESS_ERRORS:
                    row["rect"] = None
                row["text"] = get_text(node)
                row["description"] = normalize(node.description or "")
                records.append(row)
            parents = (*ancestors, (role, name))
            for index in range(node.childCount):
                walk(node.getChildAtIndex(index), parents)
        except ACCESS_ERRORS:
            return

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for index in range(desktop.childCount):
            app = desktop.getChildAtIndex(index)
            if belongs(app.get_process_id(), pid):
                walk(app, ())
    except ACCESS_ERRORS:
        return []
    return records


def within(rows, role, name):
    return [row for row in rows if (role, name) in row["ancestors"]]


def native(rows):
    return [row for row in rows if not any(role == "document web" for role, _ in row["ancestors"])]


def named(rows, name, roles):
    return [row for row in rows if row["role"] in roles and same_name(row["name"], name)]


def control(rows, name, roles, viewport, reason, focused=False):
    matches = named(rows, name, roles)
    require(len(matches) <= 1, reason)
    if matches and ENABLED <= matches[0]["states"] and in_view(matches[0], viewport):
        if not focused or "FOCUSED" in matches[0]["states"]:
            return matches[0]
    return None


def value(row):
    return row["text"] if row["text"] and "\ufffc" not in row["text"] else row["name"]


def visible_values(rows, viewport, roles):
    return {value(row) for row in rows if row["role"] in roles and in_view(row, viewport)} - {""}


def popup(rows):
    roots = named(rows, POPUP, ("document web",))
    require(len(roots) <= 1, "firefox-accessibility")
    if not roots:
        return None, []
    return roots[0], within(rows, "document web", POPUP)


def previous_delivery(rows):
    return any(same_name(row["name"], re.compile(r"(?:Previous send|Check review status.*|Retry send|Delivery result)"))
               or value(row) == "An earlier send reached Kareero on this device."
               for row in rows)


def visible_destination(rows, viewport, target, *, outlined=False):
    if not target or f"{DESTINATION} {NO_APPLICATION}" not in target["description"]:
        return False
    if any(UPGRADE_WARNING in field for row in rows for field in
           (row["name"], row["text"], row["description"])):
        return False
    if LOCAL_ALLOWED not in visible_values(rows, viewport, {"paragraph", "section", "status bar"}):
        return False
    if outlined:
        # The reviewed popup gives keyboard focus a 2px outline with a 3px offset.
        # The native component bounds cover the button, so require room for both.
        left, top, width, height = viewport
        x, y, w, h = target["rect"]
        if not (left + 5 <= x and top + 5 <= y and
                x + w + 5 <= left + width and y + h + 5 <= top + height):
            return False

    # Firefox may expose the bold name and the second line as embedded objects
    # rather than returning a flat paragraph string. Check the actual paragraph
    # and both of its visible children, in addition to the action description.
    flat = f"{DESTINATION} {NO_APPLICATION}"
    embedded = "To \ufffc on this device. \ufffc"
    candidates = [row for row in rows if row["role"] == "paragraph"
                  and (row["text"] or row["name"]) in (flat, embedded)]
    if len(candidates) != 1 or not in_view(candidates[0], viewport):
        return False
    paragraph = candidates[0]
    if (paragraph["text"] or paragraph["name"]) == flat:
        return True
    parents = (*paragraph["ancestors"], (paragraph["role"], paragraph["name"]))
    children = [row for row in rows if row["ancestors"] == parents
                and in_view(row, paragraph["rect"]) and in_view(row, viewport)]
    names = [row for row in children if row["role"] in ("static", "text") and value(row) != NO_APPLICATION]
    warnings = [row for row in children if row["role"] in ("section", "static", "text")
                and value(row) == NO_APPLICATION]
    # Some Firefox AT-SPI versions supply only bounds for a static strong element.
    # In that shape the single embedded name and the full action description above
    # supply the phrase together with its actual onscreen bounds.
    return len(names) == len(warnings) == 1 and value(names[0]) in ("Browser inbox", "")


def listing_fields(rows, viewport):
    """Only compare text whose complete bounds fit in the actual popup viewport."""
    found = set()
    headings = visible_values(rows, viewport, {"heading"})
    paragraphs = visible_values(rows, viewport, {"paragraph"})
    if TITLE in headings:
        found.add("title")
    if EMPLOYER in paragraphs:
        found.add("employer")
    if EXCERPT in paragraphs:
        found.add("excerpt")
    stamps = set()
    # These are the labelled values in the listing details, not the abbreviated cue.
    for observed in visible_values(rows, viewport, {"description value"}):
        if observed == SOURCE:
            found.add("source")
        elif observed == URL:
            found.add("url")
        else:
            match = STAMP.fullmatch(observed)
            require(match is not None, "firefox-listing-mismatch")
            stamp = match.group(1)
            try:
                instant = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
                require(instant.isoformat(timespec="milliseconds").replace("+00:00", "Z") == stamp,
                        "firefox-listing-mismatch")
            except ValueError:
                raise CheckFailure("firefox-listing-mismatch") from None
            stamps.add(stamp)
    require(len(stamps) <= 1, "firefox-listing-mismatch")
    return found, stamps


def grant_prompt(rows, viewport):
    notifications = within(native(rows), "notification", "")
    labels = {row["name"] for row in notifications if row["role"] in ("label", "heading", "list item")
              and in_view(row, viewport)}
    if f"{ADDON} requests additional settings" not in labels:
        return None
    require({"New permissions:", "New data collection:",
             "• Exchange messages with programs other than Firefox",
             "• The developer says the extension wants to collect: browsing activity, website content"} <= labels,
            "firefox-permission-prompt")
    require(control(notifications, "Deny", BUTTONS, viewport, "firefox-permission-prompt") is not None,
            "firefox-permission-prompt")
    return control(notifications, "Allow", BUTTONS, viewport, "firefox-permission-prompt")


def prompt_present(rows):
    return bool(named(within(native(rows), "notification", ""),
                      f"{ADDON} requests additional settings", ("label",)))


def confirmed(rows, viewport):
    results = named(rows, "Delivery result", ("panel", "group", "section"))
    require(len(results) <= 1, "firefox-unconfirmed-send")
    if not results or not in_view(results[0], viewport) or results[0]["description"] != RECEIPT:
        return False
    if named(rows, "Send to Kareero", BUTTONS) or named(rows, "Retry send", BUTTONS) or named(rows, "Previous send", ("heading",)):
        return False
    check = control(rows, "Check review status", BUTTONS, viewport, "firefox-unconfirmed-send", focused=True)
    return "FOCUSED" in results[0]["states"] or check is not None


class FirefoxSession:
    def __init__(self, firefox: Path, xpi: Path):
        self.firefox, self.xpi = firefox, xpi
        self.process = None
        self.generation = None
        self.window = None
        self.descendants = set()
        self.closed = False
        self.send_started = False
        self.permission_return = None
        self.observations = []

    def mark(self, step):
        require(len(self.observations) < len(FIREFOX_STEPS) and FIREFOX_STEPS[len(self.observations)] == step,
                "firefox-accessibility")
        self.observations.append(step)

    def identity(self):
        require(self.process is not None and self.process.poll() is None, "firefox-window-identity")
        try:
            proc = Path("/proc") / str(self.process.pid)
            require(proc.stat().st_uid == os.geteuid() and process_start(self.process.pid) == self.generation
                    and (proc / "exe").resolve(strict=True) == self.firefox, "firefox-window-identity")
        except (OSError, ValueError, IndexError):
            raise CheckFailure("firefox-window-identity") from None
        self.descendants.update(owned_descendants(self.process.pid))

    def owned_windows(self):
        self.identity()
        return [row for row in window_rows() if row[2] == str(self.process.pid)]

    def active(self, dialog=False):
        rows = self.owned_windows()
        mains = [row for row in rows if row[0] == self.window and row[4].endswith("Mozilla Firefox")]
        require(len(mains) == 1, "firefox-window-identity")
        if dialog:
            dialogs = [row for row in rows if row[0] != self.window and row[4] in FILE_TITLES]
            require(len(rows) == 2 and len(dialogs) == 1, "firefox-file-picker")
            target = dialogs[0][0]
        else:
            require(len(rows) == 1, "firefox-window-identity")
            target = self.window
        current = input_command("xdotool", "getactivewindow", reason="firefox-window-identity").strip()
        require(current.isdigit() and int(current) == int(target, 16), "firefox-window-identity")
        return target

    def activate(self):
        rows = self.owned_windows()
        require(len(rows) == 1 and rows[0][0] == self.window, "firefox-window-identity")
        input_command("wmctrl", "-ia", self.window, reason="firefox-window-identity")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            current = input_command("xdotool", "getactivewindow", reason="firefox-window-identity").strip()
            if current.isdigit() and int(current) == int(self.window, 16):
                self.active()
                return
            time.sleep(0.1)
        raise CheckFailure("firefox-window-identity")

    def snapshot(self, dialog=False):
        target = self.active(dialog)
        rows = firefox_tree(self.process.pid)
        require(self.active(dialog) == target, "firefox-window-identity")
        return rows

    def viewport(self, dialog=False):
        target = self.active(dialog)
        info = input_command("xwininfo", "-id", target, reason="firefox-window-identity")
        patterns = (r"Absolute upper-left X:\s+(-?\d+)", r"Absolute upper-left Y:\s+(-?\d+)",
                    r"Width:\s+(\d+)", r"Height:\s+(\d+)")
        values = [re.search(pattern, info) for pattern in patterns]
        require(all(values), "firefox-window-identity")
        return tuple(int(match.group(1)) for match in values)

    def wait(self, predicate, reason, seconds=15, dialog=False):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            rows = self.snapshot(dialog)
            if rows:
                result = predicate(rows)
                if result:
                    return result
            time.sleep(0.12)
        raise CheckFailure(reason)

    def key(self, key, reason, dialog=False):
        target = self.active(dialog)
        focus = input_command("xdotool", "getwindowfocus", reason=reason).strip()
        require(focus.isdigit() and int(focus) == int(target, 16), reason)
        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)

    def type(self, value, reason, dialog=False):
        target = self.active(dialog)
        focus = input_command("xdotool", "getwindowfocus", reason=reason).strip()
        require(focus.isdigit() and int(focus) == int(target, 16), reason)
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "6", "--", str(value), reason=reason)

    def click(self, row, reason, dialog=False):
        require(in_view(row, self.viewport(dialog)), reason)
        x, y, width, height = row["rect"]
        self.active(dialog)
        input_command("xdotool", "mousemove", str(x + width // 2), str(y + height // 2), "click", "1", reason=reason)

    def start(self):
        require(self.process is None, "firefox-start")
        try:
            self.firefox = self.firefox.resolve(strict=True)
            self.xpi = self.xpi.resolve(strict=True)
            require(self.firefox.is_file() and self.xpi.is_file(), "firefox-start")
            profile = tempfile.mkdtemp(prefix="firefox-popup-", dir=Path(os.environ["HOME"]))
            self.process = subprocess.Popen([self.firefox, "--no-remote", "--profile", profile, DEBUG_URL],
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                            start_new_session=True)
            self.generation = process_start(self.process.pid)
        except (OSError, KeyError, IndexError, ValueError):
            raise CheckFailure("firefox-start") from None
        deadline = time.monotonic() + 40
        while time.monotonic() < deadline:
            rows = self.owned_windows()
            require(len(rows) <= 1, "firefox-window-identity")
            if rows and rows[0][4].endswith("Mozilla Firefox"):
                self.window = rows[0][0]
                break
            time.sleep(0.2)
        require(self.window is not None, "firefox-start")
        self.activate()
        input_command("wmctrl", "-ir", self.window, "-b", "add,maximized_vert,maximized_horz", reason="firefox-start")
        self.mark("firefox-opened")

        def load_button(rows):
            page = within(rows, "document web", DEBUG)
            viewport = self.viewport()
            initial = control(page, "Temporary Extensions (0)", BUTTONS, viewport, "firefox-addon-load")
            return initial and control(page, "Load Temporary Add-on…", BUTTONS, viewport, "firefox-addon-load")

        self.click(self.wait(load_button, "firefox-addon-load", seconds=35), "firefox-addon-load")
        self.load_file()

        def loaded(rows):
            page = within(rows, "document web", DEBUG)
            viewport = self.viewport()
            if not control(page, "Temporary Extensions (1)", BUTTONS, viewport, "firefox-addon-load"):
                return False
            values = visible_values(page, viewport, {"section", "label", "text", "static", "paragraph", "heading",
                                                       "description value", "table cell"})
            return ADDON in values and any("listing-inbox@kareero.org" in item for item in values)

        self.wait(loaded, "firefox-addon-load", seconds=20)
        self.mark("firefox-paired-addon-loaded")

    def load_file(self):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            rows = self.owned_windows()
            if len(rows) == 2:
                break
            time.sleep(0.1)
        else:
            raise CheckFailure("firefox-file-picker")

        def chooser(rows):
            dialogs = [row for row in rows if row["role"] in ("dialog", "file chooser") and row["name"] in FILE_TITLES]
            require(len(dialogs) <= 1, "firefox-file-picker")
            return dialogs and in_view(dialogs[0], self.viewport(True))

        self.wait(chooser, "firefox-file-picker", dialog=True)
        self.key("ctrl+l", "firefox-file-picker", True)

        def location(rows, expected=None):
            choices = [row for row in rows if row["role"] in ("entry", "text")
                       and "FOCUSED" in row["states"] and ENABLED <= row["states"]
                       and in_view(row, self.viewport(True))]
            require(len(choices) <= 1, "firefox-file-picker")
            return choices and (expected is None or choices[0]["text"] == expected)

        self.wait(location, "firefox-file-picker", dialog=True)
        self.type(self.xpi, "firefox-file-picker", True)
        self.wait(lambda rows: location(rows, str(self.xpi)), "firefox-file-picker", dialog=True)
        self.key("Return", "firefox-file-picker", True)
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            rows = self.owned_windows()
            if len(rows) == 1:
                self.active()
                return
            time.sleep(0.1)
        raise CheckFailure("firefox-file-picker")

    def navigate_fixture(self):
        self.activate()
        self.key("ctrl+l", "firefox-fixture")

        def address(rows):
            bar = within(native(rows), "tool bar", "Navigation")
            return any(row["role"] in ("combo box", "entry", "text") and "FOCUSED" in row["states"]
                       and in_view(row, self.viewport()) for row in bar)

        self.wait(address, "firefox-fixture")
        self.type(URL, "firefox-fixture")
        self.key("Return", "firefox-fixture")

        def fixture(rows):
            if not self.fixture_selected(rows):
                return False
            viewport = self.viewport()
            page = within(rows, "document web", TITLE)
            return (TITLE in visible_values(page, viewport, {"heading"}) and
                    {EMPLOYER, EXCERPT} <= visible_values(page, viewport, {"paragraph"}))

        self.wait(fixture, "firefox-fixture")
        self.mark("firefox-fixture-opened")

    def fixture_selected(self, rows):
        tabs = [row for row in native(rows) if row["role"] == "page tab" and "SELECTED" in row["states"]
                and VISIBLE <= row["states"]]
        return len(tabs) == 1 and tabs[0]["name"] == TITLE

    def open_popup(self):
        def toolbar(rows):
            require(self.fixture_selected(rows) and popup(rows)[0] is None, "firefox-toolbar")
            bar = within(native(rows), "tool bar", "Navigation")
            return control(bar, "Extensions", BUTTON_ROLES, self.viewport(), "firefox-toolbar")

        self.click(self.wait(toolbar, "firefox-toolbar"), "firefox-toolbar")

        def entry(rows):
            require(self.fixture_selected(rows), "firefox-toolbar")
            menu = native(rows)
            viewport = self.viewport()
            if "Extensions" not in visible_values(menu, viewport, {"heading", "label", "section"}):
                return None
            addon_name = re.compile(r"Kareero Listing Inbox(?: Permission needed to read and change data|"
                                    r" Can (?:always )?read and change data(?: on this site)?)?")
            return control(menu, addon_name, BUTTON_ROLES, viewport, "firefox-toolbar")

        self.click(self.wait(entry, "firefox-toolbar"), "firefox-toolbar")
        self.wait(lambda rows: self.popup_rows(rows)[0], "firefox-toolbar")

    def popup_rows(self, rows):
        require(self.fixture_selected(rows), "firefox-fixture")
        root, content = popup(rows)
        if root:
            require(in_view(root, self.viewport()), "firefox-accessibility")
        return root, content

    def focus(self, name):
        deadline = time.monotonic() + 15
        for _ in range(24):
            require(time.monotonic() < deadline, "firefox-focus")
            root, rows = self.popup_rows(self.snapshot())
            require(root is not None, "firefox-focus")
            if control(rows, name, BUTTONS, root["rect"], "firefox-focus", focused=True):
                return
            require(len(named(rows, name, BUTTONS)) == 1, "firefox-focus")
            self.key("Tab", "firefox-focus")
            time.sleep(0.15)
        raise CheckFailure("firefox-focus")

    def wheel(self, direction, count):
        root, _ = self.popup_rows(self.snapshot())
        require(root is not None, "firefox-listing-mismatch")
        x, y, _, height = root["rect"]
        self.active()
        input_command("xdotool", "mousemove", str(x + 8), str(y + height // 2),
                      "click", "--repeat", str(count), str(direction), reason="firefox-listing-mismatch")
        time.sleep(0.15)

    def review(self):
        # Scroll the actual popup document, recording complete fields only when onscreen.
        found, stamps = set(), set()
        self.wheel(4, 8)
        for _ in range(12):
            root, rows = self.popup_rows(self.snapshot())
            require(root is not None, "firefox-listing-mismatch")
            require(not previous_delivery(rows), "firefox-duplicate-send")
            fields, times = listing_fields(rows, root["rect"])
            found.update(fields)
            stamps.update(times)
            require(len(stamps) <= 1, "firefox-listing-mismatch")
            if found == {"title", "employer", "source", "url", "excerpt"} and len(stamps) == 1:
                self.wheel(4, 8)
                return next(iter(stamps))
            self.wheel(5, 1)
        raise CheckFailure("firefox-listing-mismatch")

    def unread(self, rows, granted=False):
        root, content = self.popup_rows(rows)
        if not root:
            return False
        viewport = root["rect"]
        if not control(content, "Read this listing", BUTTONS, viewport, "firefox-unread"):
            return False
        require(not named(content, "Listing details", ("heading",)) and not previous_delivery(content)
                and not named(content, "Send to Kareero", BUTTONS), "firefox-unread")
        feedback = visible_values(content, viewport, {"paragraph", "section", "status bar"})
        expected = "Local delivery is allowed." if granted else "Local delivery is off. Choose Allow local delivery to enable Send."
        return expected in feedback

    def read(self):
        self.focus("Read this listing")
        self.key("Return", "firefox-focus")

        def title_visible(rows):
            root, content = self.popup_rows(rows)
            return root and TITLE in visible_values(content, root["rect"], {"heading"})

        self.wait(title_visible, "firefox-listing-mismatch")
        return self.review()

    def grant(self, stamp):
        root, rows = self.popup_rows(self.snapshot())
        require(root is not None and not named(rows, "Send to Kareero", BUTTONS) and not previous_delivery(rows),
                "firefox-duplicate-send")
        self.focus("Allow local delivery")
        self.key("Return", "firefox-permission-prompt")
        button = self.wait(lambda rows: grant_prompt(rows, self.viewport()), "firefox-permission-prompt")
        self.mark("firefox-native-grant-observed")
        self.click(button, "firefox-permission-prompt")

        # A native prompt can close or recreate the extension popup. Never grant twice.
        deadline = time.monotonic() + 16
        absence = None
        retained = False
        while time.monotonic() < deadline:
            raw = self.snapshot()
            if prompt_present(raw):
                time.sleep(0.2)
                continue
            root, content = self.popup_rows(raw)
            if not root:
                absence = absence or time.monotonic()
                if time.monotonic() - absence >= 1.0:
                    self.open_popup()
                    self.wait(lambda rows: self.unread(rows, True), "firefox-permission-denied")
                    stamp = self.read()
                    self.permission_return = "fresh-read"
                    return stamp
            else:
                absence = None
                require(not previous_delivery(content), "firefox-duplicate-send")
                feedback = visible_values(content, root["rect"], {"paragraph", "section", "status bar"})
                if LOCAL_ALLOWED in feedback:
                    if not named(content, TITLE, ("heading",)):
                        require(self.unread(raw, True), "firefox-permission-denied")
                        stamp = self.read()
                        self.permission_return = "fresh-read"
                        return stamp
                    retained = True
                    target = control(content, "Send to Kareero", BUTTONS, root["rect"], "firefox-destination")
                    # The automatic permission return must expose this choice before
                    # our own scrolling or focus can change the popup's position.
                    if visible_destination(content, root["rect"], target):
                        require(self.review() == stamp, "firefox-listing-mismatch")
                        self.permission_return = "retained"
                        return stamp
            time.sleep(0.2)
        raise CheckFailure("firefox-destination" if retained else "firefox-permission-denied")

    def send_once(self):
        require(not self.send_started and self.observations == list(FIREFOX_STEPS[:2]), "firefox-duplicate-send")
        self.navigate_fixture()
        self.open_popup()
        self.wait(self.unread, "firefox-unread")
        self.mark("firefox-unread-preview")
        stamp = self.read()
        self.mark("firefox-listing-reviewed")
        stamp = self.grant(stamp)
        require(self.permission_return in ("retained", "fresh-read"), "firefox-permission-denied")
        self.mark("firefox-local-delivery-allowed")

        def ready(rows):
            root, content = self.popup_rows(rows)
            require(root is not None and not previous_delivery(content), "firefox-duplicate-send")
            return control(content, "Send to Kareero", BUTTONS, root["rect"], "firefox-destination")

        self.wait(ready, "firefox-destination")
        self.focus("Send to Kareero")
        root, content = self.popup_rows(self.snapshot())
        require(root is not None and not previous_delivery(content), "firefox-duplicate-send")
        target = control(content, "Send to Kareero", BUTTONS, root["rect"], "firefox-focus", focused=True)
        require(target is not None, "firefox-focus")
        require(visible_destination(content, root["rect"], target, outlined=True), "firefox-destination")
        self.mark("firefox-send-focused")
        self.send_started = True
        self.key("Return", "firefox-unconfirmed-send")
        self.mark("firefox-send-activated")

        def result(rows):
            root, content = self.popup_rows(rows)
            return root and confirmed(content, root["rect"])

        self.wait(result, "firefox-unconfirmed-send", seconds=20)
        self.mark("firefox-receipt-confirmed")
        return stamp

    def close(self):
        require(not self.closed and self.observations == list(FIREFOX_STEPS[:-1]), "firefox-close")
        self.activate()
        if popup(self.snapshot())[0]:
            self.key("Escape", "firefox-close")
            self.wait(lambda rows: popup(rows)[0] is None, "firefox-close")
        self.key("ctrl+q", "firefox-close")
        deadline = time.monotonic() + 20
        answered = False
        while self.process.poll() is None and time.monotonic() < deadline:
            try:
                rows = self.snapshot()
            except CheckFailure:
                if self.process.poll() is not None:
                    break
                raise
            dialogs = within(native(rows), "dialog", "")
            viewport = self.viewport()
            button = control(dialogs, "Quit Firefox", BUTTONS, viewport, "firefox-close")
            if button and not answered:
                require("Close window and quit Firefox?" in
                        visible_values(dialogs, viewport, {"panel", "section", "label", "heading"}), "firefox-close")
                answered = True
                self.click(button, "firefox-close")
            time.sleep(0.2)
        require(self.process.poll() == 0, "firefox-close")
        self.require_retired()
        self.closed = True
        self.mark("firefox-closed")

    def require_retired(self):
        deadline = time.monotonic() + 8
        while (not group_gone(self.process.pid) or not descendants_gone(self.descendants)) and time.monotonic() < deadline:
            time.sleep(0.1)
        require(group_gone(self.process.pid) and descendants_gone(self.descendants), "firefox-retirement")

    def retire(self):
        """Clean up after a stopped trial, without turning forced termination into a pass."""
        if self.process is not None and not self.closed:
            if self.process.poll() is None:
                self.identity()
                require(force_group(self.process), "firefox-retirement")
            self.require_retired()
