"""Observe one installed Firefox delivery using native UI and physical input."""

from collections import namedtuple
from contextlib import contextmanager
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
    group_gone, in_view, input_command, normalize, owned_descendants, process_start, relations,
)
from installed_inbox_check import (CheckFailure, FIREFOX_EMPTY_NATIVE_REASONS, FIREFOX_HANDOFF_REASONS,
                                   FIREFOX_OFFER_DISPUTES,
                                   FIREFOX_PAIRED_DIAGNOSTIC, FIREFOX_PAIRED_OFFER_DISPUTES, FIREFOX_PENDING_OFFER,
                                   FIREFOX_PERMISSION_CHOICE_PREFIX, FIREFOX_PERMISSION_CHOICE_REFUSALS,
                                   FIREFOX_PERMISSION_CHOICE_TIMEOUT,
                                   FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS, FIREFOX_PERMISSION_MENU_PREFIX,
                                   FIREFOX_PERMISSION_MENU_REFUSALS,
                                   FIREFOX_POPUP_GEOMETRY_DETAILS,
                                   FIREFOX_PREOPEN, FIREFOX_PREOPEN_NATIVE_DETAILS, FIREFOX_RETURN_MENU, FIREFOX_STEPS,
                                   FirefoxPermissionInterruption, LateQuitNoticeEvidence,
                                   firefox_late_quit_notice_refusal,
                                   QuitChoiceReason, QuitChoiceStage, firefox_quit_choice_refusal,
                                   QuitPermissionReason, QuitPermissionStage, firefox_quit_permission_refusal,
                                   QuitNoticeScope, QuitNoticeEvidence, firefox_quit_notice_refusal,
                                   paired_diagnostic_reason, require)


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
QUIT_QUESTIONS = {
    "Close window and quit Firefox?": ("Cancel", "Quit Firefox"),
    "Quit Firefox or close current tab?": ("Cancel", "Close current tab", "Quit Firefox"),
}
QUIT_SHORTCUT_WARNING = "Ask before quitting with Ctrl+Q"
CLOSE_BROWSER = "firefox-close-browser"
CLOSE_PANEL = "firefox-close-panel"
CLOSE_QUESTION = "firefox-close-question"
CLOSE_INPUT = "firefox-close-input"
CLOSE_DEADLINE = "firefox-close-deadline"
CLOSE_EXIT = "firefox-close-exit"
CLOSE_SELECTION_LOST = "firefox-close-after-tab-selection"
CLOSE_TREE_LOST = "firefox-close-after-tree-acquisition"
CLOSE_PERMISSION = "firefox-close-before-panel-permission-"
DESTINATION = "To Browser inbox on this device."
NO_APPLICATION = "No application will be sent."
UPGRADE_WARNING = "Saving upgrades the inbox. Older Kareero can’t open it."
LOCAL_ALLOWED = "Local delivery is allowed."
LOCAL_OFF = "Local delivery is off. Choose Allow local delivery to enable Send."
LOCAL_OFF_AFTER_REQUEST = "Local delivery is off. You can still read listings. Choose Allow local delivery to try again."
LOCAL_CHECKING = "Checking Firefox delivery permission. You can still read this listing."
LOCAL_UNAVAILABLE = "Firefox delivery permission is unavailable. Reopen this popup to check again."
PERMISSION_PROMPT_PRESENT = "firefox-permission-prompt-present"
PERMISSION_PROMPT_UNSETTLED = "firefox-permission-prompt-unsettled"
PERMISSION_PROMPT_STALE = "firefox-permission-prompt-stale"
PERMISSION_OFFER_AMBIGUOUS = "firefox-permission-offer-ambiguous"
PERMISSION_OFFER_CHANGED = "firefox-permission-offer-changed"
PERMISSION_POPUP_ABSENT = "firefox-permission-popup-absent"
PERMISSION_UNREAD_INCOMPLETE = "firefox-permission-unread-incomplete"
PERMISSION_EVIDENCE = "firefox-permission-evidence"
PERMISSION_CONFLICT = "firefox-permission-conflict"
PERMISSION_OFFSCREEN = "firefox-permission-allowed-offscreen"
PERMISSION_ANSWERS = {
    LOCAL_ALLOWED: "allowed",
    LOCAL_OFF: "firefox-permission-off",
    LOCAL_OFF_AFTER_REQUEST: "firefox-permission-off",
    LOCAL_CHECKING: "firefox-permission-checking",
    LOCAL_UNAVAILABLE: "firefox-permission-unavailable",
}
PERMISSION_ANSWER_ROLES = {"paragraph", "section", "status bar"}
PERMISSION_PROMPT_ROLES = ("label", "heading", "list item")
PERMISSION_CAPTION = f"{ADDON} requests additional settings"
PERMISSION_LABELS = (PERMISSION_CAPTION, "New permissions:", "New data collection:",
                     "• Exchange messages with programs other than Firefox",
                     "• The developer says the extension wants to collect: browsing activity, website content")
PERMISSION_CAPTION_SUFFIX = "requests additional settings"
PERMISSION_ITEMS = tuple(label.removeprefix("• ") for label in PERMISSION_LABELS[-2:])
PERMISSION_ACTIONS = ("Deny", "Allow")
PERMISSION_MENU_ROLES = {"menu", "popup menu"}
PERMISSION_MENU_NAME = "More actions"
PERMISSION_MENU_CLASS = "popup-notification-more-actions-popup"
PERMISSION_NAMES_PENDING = "pending-permission-names"
PermissionRequestView = namedtuple(
    "PermissionRequestView", "context notification popup target content focus_ancestors focus at_target")
PermissionOffer = namedtuple("PermissionOffer", "context notification evidence target pair choices",
                            defaults=(None, ()))
PendingPermissionNames = namedtuple("PendingPermissionNames", "context notification evidence pair choices")
PermissionPair = namedtuple("PermissionPair", "empty tree panel menu", defaults=(None, None))
PermissionMenu = namedtuple("PermissionMenu", "identity role states interfaces action")
EmptyNotification = namedtuple("EmptyNotification", "identity ancestors states rect interfaces action layout frame")
NO_LAYOUT_BOUNDS = (-1, -1, -1, -1)
REVIEW_HEADINGS = {TITLE, "Listing details", "Listing excerpt"}
CHANGED_PREVIEW = {"The page changed. Open the listing you want and read it again.",
                   "This preview is no longer available for sending. Read the listing again before trying."}
STAMP = re.compile(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z) \(UTC\)")
STATES = ("FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED", "SELECTED", "ACTIVE", "EDITABLE",
          "DEFUNCT")
BUTTON_ROLES = BUTTONS + ("toggle button",)
PERMISSION_INTERACTIVE_ROLES = {*BUTTON_ROLES, "check box", "radio button", "switch", "link", "menu item",
                                "check menu item", "radio menu item", "entry", "combo box", "slider", "spin button"}
PERMISSION_INTERACTIVE_STATES = {"FOCUSABLE", "FOCUSED", "EDITABLE", "SELECTED"}
VISIBLE = {"VISIBLE", "SHOWING"}
ENABLED = {"VISIBLE", "ENABLED", "SENSITIVE"}
# about:debugging passes about-debugging-tmp-extension-install-message
# directly to the native picker. Keep exact title agreement across surfaces.
FILE_TITLES = ("Select manifest.json file or .xpi/.zip archive",
               "Select Manifest File or Package (.xpi)", "Open File", "Open")
PICKER_OWNER = "firefox-file-picker-owner"
PICKER_ACCESSIBLE = "firefox-file-picker-accessible"
PICKER_REGISTRY = "firefox-file-picker-registry"
PICKER_ROOTS = "firefox-file-picker-roots"
PICKER_INCOMPLETE = "firefox-file-picker-incomplete"
PICKER_CAPTION = "firefox-file-picker-caption"
CAPTION_X_PROPERTY = PICKER_CAPTION + "-x-property"
CAPTION_X_CONFLICT = PICKER_CAPTION + "-x-conflict"
CAPTION_WINDOW_CHANGED = PICKER_CAPTION + "-window-changed"
CAPTION_WINDOW_CONFLICT = PICKER_CAPTION + "-window-conflict"
CAPTION_OUTER_CONFLICT = PICKER_CAPTION + "-outer-conflict"
CAPTION_INNER = PICKER_CAPTION + "-inner"
CAPTION_MISSING = PICKER_CAPTION + "-missing"
CAPTION_UNKNOWN = PICKER_CAPTION + "-unknown"
CAPTION_EXTENDED = PICKER_CAPTION + "-extended"
CAPTION_CHANGED = PICKER_CAPTION + "-changed"
PICKER_SHAPE = "firefox-file-picker-shape"
PICKER_FOCUS = "firefox-file-picker-focus"


class PickerFocusFailure(CheckFailure):
    def __init__(self, predicate):
        super().__init__(PICKER_FOCUS)
        self.predicate = predicate


def require_picker_focus(condition, predicate):
    if not condition:
        raise PickerFocusFailure(predicate)

PICKER_LOCATION = "firefox-file-picker-location"
PICKER_READBACK = "firefox-file-picker-readback"
PICKER_DISMISSAL = "firefox-file-picker-dismissal"
PICKER_DISMISSAL_OWNER = PICKER_DISMISSAL + "-owner"
LOCATION_NAMES = {"", "Location", "Location:"}


class PickerIncomplete(CheckFailure):
    """An incomplete observation may be repeated under the same X ownership."""


class PickerReadFailed(CheckFailure):
    """A dismissal observation was interrupted before yielding a response."""


class PickerWindowRetired(Exception):
    """The X server reported BadWindow for the exact retiring transient."""


class FirefoxTreeIncomplete(CheckFailure):
    """An ordinary accessibility acquisition lost evidence from a branch."""

    def __init__(self):
        super().__init__("firefox-accessibility")


def same_name(actual, expected):
    return actual == expected if isinstance(expected, str) else expected.fullmatch(actual) is not None


def window_rows(reason="firefox-window-identity", *, read=None):
    output = (input_command if read is None else read)("wmctrl", "-lp", reason=reason)
    rows = []
    for line in output.splitlines():
        parts = line.split(None, 3)
        require(len(parts) == 4 and re.fullmatch(r"0x[0-9a-fA-F]+", parts[0]) is not None
                and re.fullmatch(r"-?\d+", parts[2]) is not None, reason)
        machine, _, caption = parts[3].partition(" ")
        require(machine and not any(character.isspace() for character in machine), reason)
        # wmctrl uses a single separator after the machine. Preserve any
        # additional characters in the title, even when it appears untitled.
        rows.append([*parts[:3], machine, caption])
    return rows


def window_inventory(reason, *, read=None):
    rows = window_rows(reason, read=read)
    by_window = {int(row[0], 16): row for row in rows}
    require(len(by_window) == len(rows)
            and all(xid > 0 and int(row[2]) > 0 for xid, row in by_window.items()), reason)
    return by_window


def picker_window_row(rows, main):
    mains = [row for row in rows if row[0] == main and row[4].endswith("Mozilla Firefox")]
    require(len(mains) == 1 and len(rows) <= 2, PICKER_OWNER)
    if len(rows) == 1:
        return None
    others = [row for row in rows if row[0] != main]
    require(len(others) == 1, PICKER_OWNER)
    return others[0]


def picker_properties(properties, reported_pid, pid, main):
    require(reported_pid == str(pid), PICKER_OWNER)
    return picker_window_properties(properties, pid, main)


def picker_window_properties(properties, pid, main, reason=PICKER_OWNER):
    owners = re.findall(r"^_NET_WM_PID\(CARDINAL\) = (\d+)$", properties, re.M)
    parents = re.findall(r"^WM_TRANSIENT_FOR\(WINDOW\): window id # (0x[0-9a-fA-F]+)$", properties, re.M)
    types = re.findall(r"^_NET_WM_WINDOW_TYPE\(ATOM\) = (.+)$", properties, re.M)
    require(owners == [str(pid)] and len(parents) == len(types) == 1
            and int(parents[0], 16) == int(main, 16), reason)
    atoms = {atom.strip() for atom in types[0].split(",")}
    require("_NET_WM_WINDOW_TYPE_DIALOG" in atoms and "_NET_WM_WINDOW_TYPE_NORMAL" not in atoms, reason)
    captions = []
    for prop in ("_NET_WM_NAME", "WM_NAME"):
        lines = [line for line in properties.splitlines() if line.startswith(prop)]
        require(len(lines) <= 1, CAPTION_X_PROPERTY)
        if lines:
            if re.fullmatch(re.escape(prop) + r":\s+(?:not found\.|no such atom on any window\.)", lines[0]):
                continue
            caption = re.fullmatch(re.escape(prop) + r'\([^)]*\) = "([^"]*)"', lines[0])
            require(caption is not None, CAPTION_X_PROPERTY)
            if caption.group(1):
                captions.append(caption.group(1))
    require(len(set(captions)) <= 1, CAPTION_X_CONFLICT)
    return tuple(captions)


def approved_caption(caption):
    if caption in FILE_TITLES:
        return caption
    # This distinction is diagnostic only. Both forms are refused.
    raise CheckFailure(CAPTION_EXTENDED if any(title in caption for title in FILE_TITLES) else CAPTION_UNKNOWN)


def raw_x_caption(captions):
    present = {caption for caption in captions if caption}
    require(len(present) <= 1, CAPTION_X_CONFLICT)
    return next(iter(present)) if present else None


def x_caption(captions):
    title = raw_x_caption(captions)
    return approved_caption(title) if title is not None else None


def dialog_browser(root, inner):
    return root["role"] == "dialog" and inner is not None and inner["role"] == "file chooser"


def picker_caption(root, inner, captions):
    x_title = x_caption(captions)
    outer = root.get("caption", root["name"])
    accessible = [approved_caption(outer)] if outer else []
    if inner is not None and inner["role"] == "dialog":
        caption = inner.get("caption", inner["name"])
        if caption:
            accessible.append(approved_caption(caption))
    require(len(set(accessible)) <= 1, CAPTION_OUTER_CONFLICT)
    accessible_title = accessible[0] if accessible else None
    if dialog_browser(root, inner):
        require(x_title is not None and accessible_title is not None, CAPTION_MISSING)
    require(x_title or accessible_title, CAPTION_MISSING)
    require(not (x_title and accessible_title) or x_title == accessible_title, CAPTION_OUTER_CONFLICT)
    title = x_title or accessible_title
    if inner is not None and inner["role"] == "file chooser":
        name = inner.get("caption", inner["name"])
        require(name not in FILE_TITLES or name == title, CAPTION_INNER)
    return title


def bound_window_caption(captions):
    # The two trailing entries are the fresh wmctrl titles.
    require(len(captions) >= 3, CAPTION_MISSING)
    title = raw_x_caption(captions[:-2])
    before, after = captions[-2:]
    require(title and any(not char.isspace() for char in title) and before and after, CAPTION_MISSING)
    require(before == after, CAPTION_WINDOW_CHANGED)
    require(title == before, CAPTION_WINDOW_CONFLICT)
    return title


def bound_caption(root, inner, observations):
    titles = [bound_window_caption(captions) for captions in observations]
    require(len(titles) == 2 and titles[0] == titles[1], CAPTION_CHANGED)
    return bound_accessible_caption(root, inner, titles[0])


def bound_accessible_caption(root, inner, window_title):
    outer = root.get("caption", root["name"])
    require(outer, CAPTION_MISSING)
    require(outer == window_title, CAPTION_OUTER_CONFLICT)
    name = inner.get("caption", inner["name"])
    require(name not in FILE_TITLES or name == outer, CAPTION_INNER)
    return outer


def raw_field_text(node):
    """Use complete AT-SPI characters, preserving whitespace and line endings."""
    try:
        text = node.queryText()
        length = text.characterCount
        if not isinstance(length, int) or not 0 <= length <= 4096:
            return None
        value = text.getText(0, length)
        return value if isinstance(value, str) and len(value) == length else None
    except ACCESS_ERRORS:
        return None


def field_placeholder(node):
    try:
        attributes = node.getAttributes()
        if isinstance(attributes, dict):
            value = attributes.get("placeholder-text", "")
            return value if isinstance(value, str) else ""
        if isinstance(attributes, (list, tuple)):
            return next((value.split(":", 1)[1] for value in attributes if isinstance(value, str)
                         and value.startswith("placeholder-text:")), "")
    except ACCESS_ERRORS:
        pass
    return ""


def chooser_tree(pid, browser_caption, *, debugger=False):
    """Read all native roots and the complete chooser, keeping web roots opaque only when owned."""
    records = []
    visited = 0

    def children(node, reason):
        try:
            count = node.childCount
            require(type(count) is int and 0 <= count <= 2200, reason)
            observed = [node.getChildAtIndex(index) for index in range(count)]
            if node.childCount != count:
                raise PickerIncomplete(reason)
            return observed
        except ACCESS_ERRORS:
            raise PickerIncomplete(reason) from None

    def describe(node, ancestors, path, reason):
        nonlocal visited
        visited += 1
        require(visited <= 2200 and len(ancestors) <= 55, reason)
        try:
            role, raw_name = node.getRoleName(), node.name
            if raw_name is None:
                raw_name = ""
            require(isinstance(role, str) and role and isinstance(raw_name, str), reason)
            state = node.getState()
            states = {key for key in STATES if state.contains(getattr(pyatspi, "STATE_" + key))}
            if "DEFUNCT" in states:
                raise PickerIncomplete(reason)
            owner = None
            if role in ("application", "frame", "dialog", "file chooser") or reason == PICKER_INCOMPLETE:
                try:
                    reported_owner = node.get_process_id()
                    if type(reported_owner) is int and reported_owner > 0:
                        owner = reported_owner
                except ACCESS_ERRORS:
                    pass
            result = {"role": role, "name": normalize(raw_name), "ancestors": ancestors, "path": path,
                      "owner": owner, "states": states, "rect": None, "text": "", "description": ""}
            native_path = getattr(node, "path", None)
            result["native_path"] = str(native_path) if native_path else ""
            if role in ("frame", "dialog", "file chooser"):
                result["caption"] = raw_name
            return result
        except ACCESS_ERRORS:
            raise PickerIncomplete(reason) from None

    def ancestry(row):
        return (*row["ancestors"], (row["role"], row["name"]))

    def walk(node, row, background, in_picker):
        role = row["role"]
        records.append(row)
        if role == "document web" and (background or in_picker) and not debugger:
            # A document inside a chooser is retained for refusal. Only the
            # independently identified background browser document is opaque.
            return
        in_picker = in_picker or role in ("dialog", "file chooser")
        reason = PICKER_INCOMPLETE if in_picker else PICKER_ROOTS
        if in_picker or debugger:
            try:
                if "VISIBLE" in row["states"] or "FOCUSED" in row["states"] or role in ("dialog", "file chooser"):
                    try:
                        rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
                        row["rect"] = (rect.x, rect.y, rect.width, rect.height)
                    except ACCESS_ERRORS:
                        pass
                    row["text"] = get_text(node)
                    row["description"] = normalize(node.description or "")
                if role in ("entry", "text") and "FOCUSED" in row["states"]:
                    row["raw_text"] = raw_field_text(node)
                    row["labelled_by"] = relations(node, pyatspi.RELATION_LABELLED_BY)
                    row["placeholder"] = field_placeholder(node)
                if debugger and role in ("entry", "text", "combo box") and ("tool bar", "Navigation") in row["ancestors"]:
                    row["raw_text"] = raw_field_text(node)
            except ACCESS_ERRORS:
                raise PickerIncomplete(reason) from None
        for index, child in enumerate(children(node, reason)):
            child_row = describe(child, ancestry(row), (*row["path"], index), reason)
            known_background = background and role not in ("unknown", "invalid") and child_row["role"] != "frame"
            walk(child, child_row, known_background, in_picker)

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        owned = []
        for index, app in enumerate(children(desktop, PICKER_REGISTRY)):
            owner = app.get_process_id()
            require(type(owner) is int and owner > 0, PICKER_REGISTRY)
            if owner == pid:
                owned.append((index, app))
    except ACCESS_ERRORS:
        raise PickerIncomplete(PICKER_REGISTRY) from None
    require(len(owned) <= 1, PICKER_REGISTRY)
    if not owned:
        raise PickerIncomplete(PICKER_REGISTRY)
    app_index, app = owned[0]
    app_row = describe(app, (), (app_index,), PICKER_ROOTS)
    require(app_row["role"] == "application", PICKER_ROOTS)
    app_row["registration"] = app
    records.append(app_row)
    roots = [(node, describe(node, ancestry(app_row), (app_index, index), PICKER_ROOTS))
             for index, node in enumerate(children(app, PICKER_ROOTS))]
    require(all(row["role"] not in ("unknown", "invalid") for _, row in roots), PICKER_ROOTS)
    browser_roots = [row for _, row in roots if row["role"] == "frame" and VISIBLE <= row["states"]
                     and browser_caption and row["caption"] == browser_caption]
    require(len(browser_roots) <= 1, PICKER_ROOTS)
    if debugger:
        require(len(browser_roots) == 1, PICKER_ROOTS)
    background = browser_roots[0] if browser_roots else None
    # Complete the separately owned browser branch before reading the transient.
    for node, row in sorted(roots, key=lambda root: root[1] is not background):
        try:
            walk(node, row, row is background, False)
        except PickerIncomplete as incomplete:
            known = {item["path"] for item in records}
            incomplete.rows = [*records, *(item for _, item in roots if item["path"] not in known)]
            raise
    return records


def empty_native_diagnostic(node, evidence=None):
    """Prove the direct native interfaces, returning only a fixed refusal."""
    prefix = "firefox-permission-before-empty-"
    try:
        if node.name != "":
            return prefix + "name"
        if node.description != "":
            return prefix + "description"
        children = node.childCount
        if type(children) is not int or children != 0:
            return prefix + "child-count"
        interfaces = node.get_interfaces()
        if not isinstance(interfaces, (tuple, list)) or not all(isinstance(item, str) for item in interfaces):
            return prefix + "interface-inventory"
        names = {item.rsplit(".", 1)[-1] for item in interfaces}
        if "Accessible" not in names or len(names) != len(interfaces):
            return prefix + "interface-inventory"
        # Firefox exports EditableText on hypertext roles, including static
        # chrome. The live state and the actual text and links decide whether
        # the interface belongs to an empty presentation. Never try an edit.
        if names & {"Selection", "Value"}:
            return prefix + "interactive-interface"
        if "EditableText" in names and not {"Text", "Hypertext"} <= names:
            return prefix + "interactive-interface"
        if "Text" in names:
            content = node.queryText()
            selections = content.getNSelections()
            if type(selections) is not int or selections != 0:
                return prefix + "interactive-interface"
        if "Hypertext" in names:
            links = node.queryHypertext().getNLinks()
            if type(links) is not int or links != 0:
                return prefix + "interactive-interface"
        # Firefox may expose the ancestor's click on this otherwise empty
        # descendant. Read its exact nonlocalized name; never invoke it.
        action_kind = "none"
        if "Action" in names:
            action = node.queryAction()
            count = action.nActions
            if type(count) is not int or count not in (0, 1):
                return prefix + "action"
            if count == 1:
                name = action.getName(0)
                if type(name) is not str or name != "clickAncestor":
                    return prefix + "action"
                action_kind = "ancestor"
            current_count = action.nActions
            if type(current_count) is not int or current_count != count:
                return prefix + "action"
        if "Text" in names:
            characters = content.characterCount
            if type(characters) is not int or characters != 0:
                return prefix + "text-count"
            if content.getText(0, 0) != "":
                return prefix + "text-value"
        children = node.childCount
        if type(children) is not int or children != 0:
            return prefix + "child-count-changed"
        if evidence is not None:
            evidence["empty_interfaces"] = frozenset(names)
            evidence["empty_action"] = action_kind
        return None
    except (*ACCESS_ERRORS, IndexError, TypeError):
        return prefix + "read"


def empty_native_notification(node):
    """Prove emptiness without treating a failed optional interface as empty."""
    return empty_native_diagnostic(node) is None


def permission_menu_candidate(row):
    return (row.get("role") in PERMISSION_MENU_ROLES or row.get("name") == PERMISSION_MENU_NAME
            or "permission_menu_attributes" in row)


def bounded_permission_menu_action_name(actions):
    try:
        name = actions.getName(0)
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        return None
    return name if type(name) is str and 0 < len(name) <= 64 else None


def inner_permission_action(node):
    """Read the inner button's own nonlocalized action without invoking it."""
    try:
        action = node.queryAction()
        count = action.nActions
        if type(count) is int and count == 1:
            name = action.getName(0)
            if type(name) is str and name in ("press", "click") and action.getName(0) == name:
                count = action.nActions
                if type(count) is int and count == 1:
                    return name
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        pass
    return None


def inner_permission_text(node):
    """Keep the complete interface and raw text evidence for an inner choice."""
    try:
        interfaces = node.get_interfaces()
        if not isinstance(interfaces, (tuple, list)) or not all(type(item) is str for item in interfaces):
            return None
        names = frozenset(item.removeprefix("org.a11y.atspi.") for item in interfaces)
        if (len(names) != len(interfaces) or "Accessible" not in names
                or not all(name.isascii() and name.isalpha() and name[0].isupper() for name in names)):
            return None
        if "Text" not in names:
            return names, None
        text = node.queryText()
        count = text.characterCount
        if type(count) is not int or not 0 <= count <= 14000:
            return None
        value = text.getText(0, count)
        if type(value) is str and len(value) == count:
            after = text.characterCount
            if type(after) is int and after == count:
                return names, value
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        pass
    return None


def permission_menu_action(node, *, read_delegated, diagnose):
    try:
        actions = node.queryAction()
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        return None, "interface-read"
    if actions is None:
        return None, "interface-read"

    try:
        before = actions.nActions
        first = (bounded_permission_menu_action_name(actions)
                 if type(before) is int and before == 1 and (read_delegated or diagnose) else None)
        after = actions.nActions
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        return None, "count-read"
    if any(type(count) is not int or count < 0 for count in (before, after)):
        return None, "count-malformed"
    if before != after:
        return None, "count-changed"
    if before == 0:
        return "zero", None
    if before > 1:
        return None, "multiple"
    if not (read_delegated or diagnose):
        return None, "action"
    if first is None or bounded_permission_menu_action_name(actions) != first:
        return None, "single-metadata"
    if first != "clickAncestor":
        return None, "other"
    return ("delegated", None) if read_delegated else (None, "inherited")


def read_permission_menu(node, row, *, read_delegated_menu=False, diagnose_menu_action=False):
    """Prove the stock menu directly, including channels omitted for hidden rows."""
    prefix = FIREFOX_PERMISSION_MENU_PREFIX
    reason = prefix + "name"
    try:
        attributes = row.get("permission_menu_attributes")
        require(attributes == "exact", prefix + (attributes if attributes in ("tag", "class") else "attributes"))
        require(row["role"] in PERMISSION_MENU_ROLES, prefix + "role")
        require(row["name"] == PERMISSION_MENU_NAME and node.name == PERMISSION_MENU_NAME, reason)
        require("VISIBLE" not in row["states"], prefix + "visible")
        require("SHOWING" not in row["states"], prefix + "showing")
        require(not row["states"] & {"ACTIVE", "SELECTED", "FOCUSED", "FOCUSABLE", "EDITABLE"}, prefix + "state")

        reason = prefix + "description"
        require(node.description == "", reason)
        reason = prefix + "interface"
        interfaces = node.get_interfaces()
        require(isinstance(interfaces, (tuple, list))
                and all(isinstance(item, str) and item for item in interfaces), reason)
        names = frozenset(item.removeprefix("org.a11y.atspi.") for item in interfaces)
        require(len(names) == len(interfaces) and "Accessible" in names
                and names <= {"Accessible", "Action", "Collection", "Component", "Hypertext", "Text"}, reason)

        reason = prefix + "children"
        count = node.childCount
        require(type(count) is int and count == 0, reason)
        # A complete inventory distinguishes absent interfaces from failed reads.
        reason = prefix + "text"
        if "Text" in names:
            text = node.queryText()
            characters, selections = text.characterCount, text.getNSelections()
            require(type(characters) is int and characters == 0 and type(selections) is int and selections == 0
                    and text.getText(0, 0) == "", reason)
            characters = text.characterCount
            require(type(characters) is int and characters == 0, reason)
        if "Hypertext" in names:
            links = node.queryHypertext().getNLinks()
            require(type(links) is int and links == 0, reason)
        reason = prefix + "action"
        # A complete inventory without Action proves the shell exposes no actions.
        action = "zero"
        if "Action" in names:
            action, fault = permission_menu_action(node, read_delegated=read_delegated_menu,
                                                   diagnose=diagnose_menu_action)
            if fault is not None:
                if diagnose_menu_action:
                    row["permission_menu_action_fault"] = fault
                raise CheckFailure(reason)

        if action == "delegated":
            reason = prefix + "ownership"
            owner = node.get_process_id()
            require(type(owner) is int and owner == row["owner"] and str(node.path) == row["native_path"], reason)
        reason = prefix + "children"
        count = node.childCount
        require(type(count) is int and count == 0, reason)
        reason = prefix + "state"
        state = node.getState()
        require(state is not None, reason)
        states = {key for key in STATES if state.contains(getattr(pyatspi, "STATE_" + key))}
        require(states == row["states"], reason)
        reason = prefix + "role"
        require(node.getRoleName() == row["role"], reason)
        row["permission_menu_interfaces"] = names
        row["permission_menu_action"] = action
    except CheckFailure as failed:
        row["permission_menu_failure"] = failed.reason
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        row["permission_menu_failure"] = reason


def component_bounds(node):
    rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
    return rect.x, rect.y, rect.width, rect.height


def typed_bounds(rect, *, positive=False):
    minimum = 1 if positive else 0
    return (isinstance(rect, tuple) and len(rect) == 4 and all(type(value) is int for value in rect)
            and rect[2] >= minimum and rect[3] >= minimum)


def no_layout_bounds(rect):
    return (isinstance(rect, tuple) and len(rect) == 4 and all(type(value) is int for value in rect)
            and rect == NO_LAYOUT_BOUNDS)


def empty_frame_proof(frame):
    return native_identity(frame), frame["ancestors"], frame["rect"]


class _EmptyGeometryContext(str):
    """Keep the original reason in snapshots and carry a closed cause for popup refusal."""

    def __new__(cls, cause):
        reason = super().__new__(cls, "firefox-permission-before-empty-geometry-context")
        reason.cause = cause
        return reason

    def __getnewargs__(self):
        return (self.cause,)


def corroborate_no_layout(desktop, lineage, pid, row):
    """Four minus ones do not prove a live Component; rejoin its original native tree."""
    prefix = "firefox-permission-before-empty-"
    if "Component" not in row["empty_interfaces"]:
        return prefix + "geometry-interface"
    frames = [(node, entry) for node, entry, _ in lineage if entry["role"] == "frame"]
    application = lineage[0][1]
    if len(frames) != 1:
        return _EmptyGeometryContext("frame")
    if application["role"] != "application" or application.get("registration") != lineage[0][0]:
        return _EmptyGeometryContext("registration")
    frame_node, frame = frames[0]
    if not VISIBLE <= frame["states"] or not typed_bounds(frame["rect"], positive=True):
        return prefix + "frame-geometry"

    def refresh():
        # Reacquire by the original traversal under the live registration, not
        # by a second notification with the same empty presentation.
        parent = desktop
        for original, entry, raw_name in lineage:
            parent.clear_cache()
            count, index = parent.childCount, entry["path"][-1]
            if type(count) is not int or not 0 <= index < count <= 2200:
                return "siblings"
            current = parent.getChildAtIndex(index)
            if current is None:
                return "siblings"
            if current != original:
                if entry is row:
                    return "identity"
                return "registration" if entry is application else "ancestor"
            if parent.childCount != count:
                return "siblings"
            current.clear_cache()
            owner = current.get_process_id()
            state = current.getState()
            if type(owner) is not int or owner != pid:
                return "identity"
            if state is None:
                return "unreadable"
            if current.getRoleName() != entry["role"]:
                if entry is row:
                    return "identity"
                return "registration" if entry is application else "ancestor"
            if (current.name or "") != raw_name:
                return "presentation"
            states = {key for key in STATES if state.contains(getattr(pyatspi, "STATE_" + key))}
            if "DEFUNCT" in states or states != entry["states"]:
                return "presentation"
            if entry["role"] in ("application", "frame", "notification"):
                path = getattr(current, "path", None)
                if not path or str(path) != entry.get("native_path") or entry.get("owner") != pid:
                    return "identity"
            parent = current
        return None

    node = lineage[-1][0]
    def same_content(traversal):
        evidence = {}
        diagnostic = empty_native_diagnostic(node, evidence)
        if diagnostic is not None:
            return diagnostic
        if any(evidence[key] != row[key] for key in ("empty_interfaces", "empty_action")):
            return _EmptyGeometryContext(traversal + "-interfaces-actions")
        return None

    traversal = "first"
    try:
        cause = refresh()
        if cause is not None:
            return _EmptyGeometryContext(traversal + "-" + cause)
        diagnostic = same_content(traversal)
        if diagnostic is not None:
            return diagnostic
        try:
            second = component_bounds(node)
        except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
            return prefix + "geometry-read"
        if not no_layout_bounds(second):
            return prefix + "geometry-changed"
        # Check the object is still reachable and live after the second read;
        # a default sentinel returned on a lost object cannot finish the proof.
        traversal = "second"
        cause = refresh()
        if cause is not None:
            return _EmptyGeometryContext(traversal + "-" + cause)
        diagnostic = same_content(traversal)
        if diagnostic is not None:
            return diagnostic
        try:
            live_frame = component_bounds(frame_node)
        except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
            return prefix + "geometry-read"
        if not typed_bounds(live_frame, positive=True) or live_frame != frame["rect"]:
            return prefix + "frame-geometry"
    except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError):
        return _EmptyGeometryContext(traversal + "-unreadable")
    row.update(empty_layout="no-layout", empty_frame=empty_frame_proof(frame))
    return None


def firefox_tree(pid, *, chooser_only=False, browser_caption=None, debugger=False, read_permission_choices=False,
                 read_delegated_menu=False, diagnose_menu_action=False, read_shutdown_tabs=False,
                 read_permission_request=False):
    """Keep the complete ordinary tree or refuse the acquisition as a whole."""
    if chooser_only or debugger:
        return chooser_tree(pid, browser_caption, debugger=debugger)
    records, structure = [], []
    shutdown_interactive = set()
    native_title_nodes = {}
    structure_complete = True
    visited = 0

    def children(node):
        count = node.childCount
        if type(count) is not int or not 0 <= count <= 2200:
            raise FirefoxTreeIncomplete()
        found = [node.getChildAtIndex(index) for index in range(count)]
        if node.childCount != count or any(child is None for child in found):
            raise FirefoxTreeIncomplete()
        return found

    def walk(node, ancestors, path, lineage=()):
        nonlocal visited, structure_complete
        visited += 1
        require(visited <= 2200 and len(ancestors) <= 55, "firefox-accessibility")
        native_branch = not any(role == "document web" for role, _ in ancestors)
        if native_branch or (read_permission_request and ("document web", POPUP) in ancestors):
            node.clear_cache()
        role = node.getRoleName()
        notification_branch = native_branch and (role == "notification" or
                              any(parent_role == "notification" for parent_role, _ in ancestors))
        try:
            supplied_name = node.name
        except ACCESS_ERRORS:
            if read_permission_choices and notification_branch and role in BUTTONS:
                raise CheckFailure(FIREFOX_PERMISSION_CHOICE_PREFIX + "witness") from None
            raise
        raw_name = supplied_name or ""
        if not isinstance(role, str) or not role or not isinstance(raw_name, str):
            raise FirefoxTreeIncomplete()
        name = normalize(raw_name)
        state = node.getState()
        if state is None:
            raise FirefoxTreeIncomplete()
        row = {"role": role, "name": name, "ancestors": ancestors, "path": path,
               "states": {key for key in STATES if state.contains(getattr(pyatspi, "STATE_" + key))}}
        if (read_shutdown_tabs and native_branch and role == "check box"
                and any(parent_role in ("panel", "dialog") and parent_name in QUIT_QUESTIONS
                        for parent_role, parent_name in ancestors)):
            try:
                row["states"].update(flag for flag in ("CHECKED", "INDETERMINATE")
                                     if state.contains(getattr(pyatspi, "STATE_" + flag)))
            except ACCESS_ERRORS:
                # A failed preference read is a refusal, not a disappearing shutdown tree.
                raise CheckFailure(CLOSE_QUESTION) from None
        if "DEFUNCT" in row["states"]:
            raise FirefoxTreeIncomplete()
        current_native_window = (native_branch and role in ("frame", "dialog", "file chooser")
                                 and bool({"ACTIVE", "FOCUSED"} & row["states"]))
        if native_branch:
            owner = node.get_process_id()
            if type(owner) is not int or owner <= 0:
                raise FirefoxTreeIncomplete()
            native_path = getattr(node, "path", None)
            row.update(owner=owner, native_path=str(native_path) if native_path else "")
            # Keep only structural metadata for native chrome, including hidden
            # siblings and the boundary of each web document. Never collect its
            # page content into this native topology witness.
            structure.append((path, row["native_path"], owner, role, VISIBLE <= row["states"]))
            if (read_shutdown_tabs and any(parent_role == "dialog" for parent_role, _ in ancestors)
                    and quit_interactive(row)):
                shutdown_interactive.add(path)
            if role == "application":
                row["registration"] = node
                row["raw_application_name"] = bounded_application_name(raw_name)
            if role in ("frame", "dialog", "file chooser"):
                row["caption"] = raw_name
        elif (read_permission_request and role in BUTTONS and name == "Allow local delivery"
              and ("document web", POPUP) in ancestors):
            # The permission walk rechecks this original control across
            # independent reads, without collecting identities from page text.
            row["owner"] = node.get_process_id()
            native_path = getattr(node, "path", None)
            row["native_path"] = str(native_path) if native_path else ""
        if role in ("frame", "dialog", "document web") and not VISIBLE <= row["states"] and not current_native_window:
            return
        if notification_branch and role != "document web":
            marks = native_permission_marks(node, evidence=row)
            if marks:
                row["permission_marks"] = marks
            if read_permission_choices and owner == pid and role in BUTTONS and has_permission_mark(row, "inner-button"):
                row["permission_choice_name"] = (
                    supplied_name if type(supplied_name) is str and supplied_name in ("", *PERMISSION_ACTIONS) else None)
                row["permission_choice_action"] = inner_permission_action(node)
            if permission_menu_candidate(row):
                read_permission_menu(node, row, read_delegated_menu=read_delegated_menu and owner == pid,
                                     diagnose_menu_action=diagnose_menu_action and owner == pid)
        geometry_failed = False
        if "VISIBLE" in row["states"]:
            try:
                row["rect"] = component_bounds(node)
            except (*ACCESS_ERRORS, AttributeError, IndexError, TypeError) as error:
                # This optional interface supplies geometry, never branch absence.
                # Only this narrow notification check gives malformed reads a new refusal.
                if not isinstance(error, ACCESS_ERRORS) and not (notification_branch and role == "notification"):
                    raise
                geometry_failed = True
                row["rect"] = None
            if "permission_choice_name" in row and VISIBLE <= row["states"]:
                proof = inner_permission_text(node)
                row["permission_choice_text"] = proof
                row["text"] = normalize(proof[1] or "") if proof is not None else ""
            else:
                row["text"] = get_text(node)
            row["description"] = normalize(node.description or "")
            if role in ("dialog", "file chooser"):
                row["caption"] = raw_name
                native_path = getattr(node, "path", None)
                row["native_path"] = str(native_path) if native_path else ""
            if role in ("entry", "text") and "FOCUSED" in row["states"] and any(
                    parent_role in ("dialog", "file chooser") for parent_role, _ in ancestors) and not any(
                    parent_role == "document web" for parent_role, _ in ancestors):
                row["raw_text"] = raw_field_text(node)
                row["labelled_by"] = relations(node, pyatspi.RELATION_LABELLED_BY)
                row["placeholder"] = field_placeholder(node)
            records.append(row)
        elif (notification_branch or current_native_window or
              native_branch and (role == "application" or
                                 role in MENU_TITLE_TAG_ROLES and name == MENU_TITLE or
                                 read_shutdown_tabs and role == "page tab")):
            # Shutdown also needs to rule out selection on a hidden native tab.
            # Hidden records cannot establish current visibility or a permission answer.
            row.update(rect=None, text="", description="")
            records.append(row)
        if native_branch and role in MENU_TITLE_TAG_ROLES and "text" in row:
            native_title_nodes[path] = (node, row)
        parents = (*ancestors, (role, name))
        lineage = (*lineage, (node, row, raw_name))
        subtree = children(node)
        if notification_branch and role == "notification" and not subtree:
            diagnostic = empty_native_diagnostic(node, row)
            if (diagnostic is None and VISIBLE <= row["states"]
                    and not row["states"] & {"ACTIVE", "FOCUSED", "FOCUSABLE", "SELECTED", "EDITABLE"}):
                if geometry_failed:
                    diagnostic = "firefox-permission-before-empty-geometry-read"
                elif no_layout_bounds(row["rect"]):
                    diagnostic = corroborate_no_layout(desktop, lineage, pid, row)
                elif not typed_bounds(row["rect"]):
                    diagnostic = "firefox-permission-before-empty-geometry"
            row["empty_native"] = diagnostic is None
            if diagnostic is not None:
                row["empty_native_reason"] = diagnostic
        for index, child in enumerate(subtree):
            walk(child, parents, (*path, index), lineage)
        if node.childCount != len(subtree):
            raise FirefoxTreeIncomplete()
        if native_branch and role != "document web":
            # Child count alone misses a replacement or a same-count reorder.
            # Keep the ordinary diagnostic, but withhold the structural proof.
            try:
                if any(node.getChildAtIndex(index) != child for index, child in enumerate(subtree)):
                    structure_complete = False
            except ACCESS_ERRORS:
                structure_complete = False

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        if desktop is None:
            raise FirefoxTreeIncomplete()
        applications = children(desktop)
        for index, app in enumerate(applications):
            owner = app.get_process_id()
            if type(owner) is not int or owner <= 0:
                raise FirefoxTreeIncomplete()
            if belongs(owner, pid):
                walk(app, (), (index,))
        if desktop.childCount != len(applications):
            raise FirefoxTreeIncomplete()
        if any(desktop.getChildAtIndex(index) != app for index, app in enumerate(applications)):
            structure_complete = False
    except ACCESS_ERRORS:
        raise FirefoxTreeIncomplete() from None
    if structure_complete:
        observe_menu_title_tags(native_title_nodes)
        for frame in (row for row in records if row["role"] == "frame" and row.get("native_path")):
            path = frame["path"]
            frame["native_tree"] = tuple(item for item in structure if item[0][:len(path)] == path)
            if read_shutdown_tabs:
                frame["shutdown_interactive"] = frozenset(
                    item for item in shutdown_interactive if item[:len(path)] == path)
    return records


def within(rows, role, name):
    return [row for row in rows if (role, name) in row["ancestors"]]


def native(rows):
    return [row for row in rows if not any(role == "document web" for role, _ in row["ancestors"])]


def descends(row, root):
    return len(row["path"]) > len(root["path"]) and row["path"][:len(root["path"])] == root["path"]


def picker_descendant(row, root):
    parents = (*root["ancestors"], (root["role"], root["name"]))
    return descends(row, root) and row["ancestors"][:len(parents)] == parents


def picker_chain(root, inner):
    return tuple((row["path"], row.get("native_path", ""), row["role"], tuple(role for role, _ in row["ancestors"]))
                 for row in (root, inner) if row is not None)


def picker_identity(chooser):
    root, _, _, inner, title = chooser
    result = picker_chain(root, inner), title
    return (*result, "bound-load") if root.get("bound_load") else result


def bound_identity(identity):
    return identity is not None and identity[2:] == ("bound-load",)


def require_picker(chooser, identity):
    # Separate shape loss from a momentary lack of a usable location. A nested
    # observation must not silently become the older single-chooser shape.
    require_picker_focus(chooser is not None, "chooser")
    current = picker_identity(chooser)
    require(current[0] == identity[0] and current[2:] == identity[2:], PICKER_SHAPE)
    require(current[1] == identity[1], CAPTION_CHANGED)


def complete_ancestry(rows, subtree):
    index = {row["path"]: row for row in rows}
    require(len(index) == len(rows), PICKER_SHAPE)
    for row in subtree:
        require(len(row["path"]) == len(row["ancestors"]) + 1, PICKER_SHAPE)
        for depth, expected in enumerate(row["ancestors"]):
            parent = index.get(row["path"][:depth + 1])
            require(parent is not None and (parent["role"], parent["name"]) == expected, PICKER_SHAPE)


def intersects(row, viewport):
    rect = row.get("rect")
    if not rect or min(rect[2:]) <= 0:
        return False
    x, y, width, height = rect
    left, top, window_width, window_height = viewport
    return x < left + window_width and y < top + window_height and x + width > left and y + height > top


def accessible_picker(rows, captions, viewport, identity=None, *, bound_titles=None, dismissing_title=None):
    native_rows = native(rows)
    windows = [row for row in native_rows if row["role"] in ("dialog", "file chooser")]
    visible = [row for row in native_rows if VISIBLE <= row["states"] and row["role"] != "document web"]
    choosers = [row for row in visible if row["role"] == "file chooser"]
    dialogs = [row for row in visible if row["role"] == "dialog"]
    require(len(choosers) <= 2 and len(dialogs) <= 1, PICKER_SHAPE)
    if not choosers and not dialogs:
        require(identity is None, PICKER_SHAPE)
        return None
    # A showing inner browser alone cannot establish the native outer window.
    for chooser in (*choosers, *dialogs):
        for depth, (role, name) in enumerate(chooser["ancestors"]):
            if role not in ("dialog", "file chooser"):
                continue
            outer = [row for row in rows if row["path"] == chooser["path"][:depth + 1]
                     and (row["role"], row["name"]) == (role, name)]
            if len(outer) != 1 or not VISIBLE <= outer[0]["states"]:
                require(identity is None and len(choosers) + len(dialogs) == 1, PICKER_SHAPE)
                return None
    inner = None
    if len(choosers) == 2:
        root, inner = sorted(choosers, key=lambda row: len(row["path"]))
        require(not dialogs and "ACTIVE" in root["states"] and "ACTIVE" not in inner["states"]
                and picker_descendant(inner, root), PICKER_SHAPE)
    elif choosers and dialogs:
        root, inner = sorted((choosers[0], dialogs[0]), key=lambda row: len(row["path"]))
        require(picker_descendant(inner, root), PICKER_SHAPE)
        if dialog_browser(root, inner):
            require("ACTIVE" in root["states"] and "ACTIVE" not in inner["states"], PICKER_SHAPE)
    else:
        root = choosers[0] if choosers else dialogs[0]
    chain = (root, inner) if inner is not None else (root,)
    native_paths = [row.get("native_path") for row in chain]
    require(all(native_paths) and len(set(native_paths)) == len(native_paths), PICKER_SHAPE)
    require(identity is None or picker_chain(root, inner) == identity[0], PICKER_SHAPE)
    # Check the whole selected outer subtree before filtering out web rows or
    # nonshowing controls. Those nodes cannot lend authority to the native picker.
    subtree = [row for row in rows if descends(row, root)]
    require(all(picker_descendant(row, root) and row["role"] != "document web"
                and not any(role == "document web" for role, _ in row["ancestors"]) for row in subtree), PICKER_SHAPE)
    require(len({row["path"] for row in subtree}) == len(subtree), PICKER_SHAPE)
    extra = [row for row in windows if row not in chain]
    if (identity is None and inner is None and len(extra) == 1 and extra[0]["role"] == "file chooser"
            and picker_descendant(extra[0], root) and not VISIBLE <= extra[0]["states"]):
        # A browser widget that has not finished appearing cannot establish the
        # older single-chooser shape. Wait for the complete nested observation.
        return None
    require(not extra, PICKER_SHAPE)
    outer_title = root.get("caption", root["name"])
    nested = inner is not None and inner["role"] == "file chooser" and root["role"] in ("dialog", "file chooser")
    unapproved = any(title and title not in FILE_TITLES for title in (*captions, outer_title))
    bound = bound_identity(identity) or (bound_titles is not None and nested and unapproved)
    if bound:
        require(nested and (bound_titles is not None or dismissing_title is not None)
                and "ACTIVE" in root["states"] and "ACTIVE" not in inner["states"],
                PICKER_SHAPE)
        complete_ancestry(rows, [root, *subtree])
        applications = [row for row in rows if row["role"] == "application"]
        require(len(applications) == 1 and applications[0].get("owner") is not None
                and all(row.get("owner") == applications[0]["owner"] for row in (root, *subtree)), PICKER_OWNER)
        title = (bound_accessible_caption(root, inner, dismissing_title) if dismissing_title is not None
                 else bound_caption(root, inner, bound_titles))
        root = {**root, "bound_load": True}
    else:
        title = picker_caption(root, inner, captions)
    require(identity is None or title == identity[1], CAPTION_CHANGED)
    require(identity is None or bound == bound_identity(identity), PICKER_SHAPE)
    # The outer GTK frame may include title and border extents outside the X
    # client. Individual file controls must fit, but the outer frame need not.
    rect = root.get("rect")
    if rect and min(rect[2:]) > 0 and not intersects(root, viewport):
        return None
    content = [row for row in visible if descends(row, inner if inner is not None else root)]
    if not choosers:
        buttons = {row["name"] for row in content if row["role"] in BUTTONS and in_view(row, viewport)}
        lists = [row for row in content if row["role"] in ("tree table", "table", "tree", "list")
                 and intersects(row, viewport)]
        if not {"Open", "Cancel"} <= buttons or not lists:
            return None
    focused = [row for row in (root, *subtree) if "FOCUSED" in row["states"]]
    require_picker_focus(len(focused) <= 1, "competing")
    if bound:
        require_picker_focus(not any("FOCUSED" in row["states"] and row["path"] != root["path"]
                                     and not descends(row, root) for row in native_rows), "outside")
    if focused:
        require_picker_focus(VISIBLE <= focused[0]["states"], "hidden")
        require_picker_focus(inner is None or picker_descendant(focused[0], inner), "outside")
    return root, content, focused[0] if focused else None, inner, title


def location_identity(location):
    return location["path"], location.get("native_path", "")


def bound_initial_focus(chooser, viewport):
    focused = chooser[2]
    require_picker_focus(focused is not None and focused["role"] in ("table", "tree table")
                         and ENABLED | {"FOCUSED", "FOCUSABLE"} <= focused["states"] and in_view(focused, viewport)
                         and focused.get("native_path"), "initial")


def picker_location(chooser, viewport):
    if chooser is None:
        return None
    _, content, focused, inner, _ = chooser
    fields = [row for row in content if row["role"] in ("entry", "text") and {"FOCUSABLE", "FOCUSED"} & row["states"]
              and ENABLED <= row["states"] and in_view(row, viewport)
              and row["name"] in LOCATION_NAMES and row.get("labelled_by", "") in LOCATION_NAMES
              and "search" not in (row["description"] + " " + row.get("placeholder", "")).casefold()]
    if inner is not None:
        fields = [row for row in fields if {"FOCUSABLE", "EDITABLE"} <= row["states"]]
    return focused if len(fields) == 1 and fields[0] == focused else None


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


def debugger_context(rows, browser_caption, reason):
    applications = [row for row in rows if row["role"] == "application"]
    require(len(applications) == 1 and applications[0].get("registration") is not None, reason)
    app = applications[0]
    frames = [row for row in rows if row["role"] == "frame" and VISIBLE <= row["states"]
              and row.get("caption") == browser_caption and picker_descendant(row, app)]
    require(len(frames) == 1, reason)
    frame = frames[0]
    documents = [row for row in rows if row["role"] == "document web" and row["name"] == DEBUG
                 and VISIBLE <= row["states"] and picker_descendant(row, frame)]
    require(len(documents) == 1, reason)
    document = documents[0]
    identities = tuple(location_identity(row) for row in (app, frame, document))
    require(all(path and native_path for path, native_path in identities), reason)
    # Native paths are the identity; re-enumerating registrations or native
    # roots can change their positional indices while a transient opens.
    return (app["registration"], *(native_path for _, native_path in identities)), frame, document


def debugger_page(rows, viewport, browser_caption, count):
    reason = "firefox-addon-load"
    context, frame, document = debugger_context(rows, browser_caption, reason)
    require(not any(row["role"] in ("dialog", "file chooser") for row in rows), reason)
    tabs = [row for row in native(rows) if row["role"] == "page tab" and "SELECTED" in row["states"]
            and VISIBLE <= row["states"]]
    require(len(tabs) == 1 and tabs[0]["name"] == DEBUG and picker_descendant(tabs[0], frame), reason)
    address = [row for row in native(rows) if row["role"] in ("entry", "text", "combo box")
               and ("tool bar", "Navigation") in row["ancestors"] and row.get("raw_text") == DEBUG_URL
               and picker_descendant(row, frame) and in_view(row, viewport)]
    require(len(address) == 1, reason)
    page = [row for row in rows if picker_descendant(row, document)]
    counts = named(page, re.compile(r"Temporary Extensions \(\d+\)"), BUTTONS)
    require(len(counts) == 1 and control(page, f"Temporary Extensions ({count})", BUTTONS, viewport, reason), reason)
    return context, page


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


def permission_answer(rows, viewport):
    """Classify one current answer and authorize only an exact visible allowed value."""
    candidates = [row for row in rows if row["role"] in PERMISSION_ANSWER_ROLES and "VISIBLE" in row["states"]]
    answers = {PERMISSION_ANSWERS[observed] for row in candidates for observed in (row["name"], row["text"])
               if observed in PERMISSION_ANSWERS}
    if len(answers) > 1:
        return PERMISSION_CONFLICT
    if not answers:
        return PERMISSION_EVIDENCE
    answer = next(iter(answers))
    matching = [row for row in candidates if PERMISSION_ANSWERS.get(value(row)) == answer]
    if any(in_view(row, viewport) for row in matching):
        return answer
    if answer == "allowed":
        left, top, width, height = viewport
        for row in matching:
            if row["rect"]:
                x, y, w, h = row["rect"]
                if w > 0 and h > 0 and (x < left or y < top or x + w > left + width or y + h > top + height):
                    return PERMISSION_OFFSCREEN
    return PERMISSION_EVIDENCE


def reviewed_listing(rows):
    """Detect reviewed content even when the expected title has not been painted."""
    headings = {observed for row in rows if row["role"] == "heading"
                for observed in (row["name"], value(row)) if observed}
    fields = {observed for row in rows for observed in (row["name"], row["text"], row["description"]) if observed}
    require(not headings - REVIEW_HEADINGS - {"Listing preview"} and not fields & CHANGED_PREVIEW,
            "firefox-listing-mismatch")
    reviewed_fields = {TITLE, EMPLOYER, SOURCE, URL, EXCERPT, "Listing ready to review.",
                       f"{DESTINATION} {NO_APPLICATION}", "To \ufffc on this device. \ufffc"}
    return bool(headings & REVIEW_HEADINGS or fields & reviewed_fields
                or any(STAMP.fullmatch(field) or re.fullmatch(r"Read \d{2}:\d{2}:\d{2} UTC", field) for field in fields)
                or named(rows, "Read this listing again", BUTTONS) or named(rows, "Send to Kareero", BUTTONS)
                or any(row["role"] == "description value" for row in rows)
                or any(row["role"] in ("section", "panel", "group") and
                       row["name"] in REVIEW_HEADINGS | {"Kareero delivery"} for row in rows))


def unread_return_reason(rows, viewport):
    matches = named(rows, "Read this listing", BUTTONS)
    if len(matches) > 1:
        return PERMISSION_CONFLICT
    if (not matches or not ENABLED <= matches[0]["states"] or not in_view(matches[0], viewport)
            or any("Reading this listing…" in (row["name"], row["text"]) for row in rows)):
        return PERMISSION_UNREAD_INCOMPLETE
    return None


def visible_destination(rows, viewport, target, *, outlined=False):
    if not target or f"{DESTINATION} {NO_APPLICATION}" not in target["description"]:
        return False
    if any(UPGRADE_WARNING in field for row in rows for field in
           (row["name"], row["text"], row["description"])):
        return False
    if permission_answer(rows, viewport) != "allowed":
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


def native_identity(row):
    return row.get("path"), row.get("native_path"), row.get("owner")


def receipt_branch(root, frame, pid):
    path = root["path"]
    prefix = frame["path"]
    require(descends(root, frame), CLOSE_PANEL)
    chain = sorted((position, identity, owner, role) for position, identity, owner, role, visible
                   in frame["native_tree"] if path[:len(position)] == position
                   and len(position) >= len(prefix))
    require([position for position, *_ in chain] ==
            [path[:length] for length in range(len(prefix), len(path) + 1)]
            and all(identity and owner == pid for _, identity, owner, _ in chain)
            and chain[-1][1:] == (root.get("native_path"), pid, "document web"), CLOSE_PANEL)
    return tuple(entry[1:] for entry in chain)


def bounded_application_name(name):
    return name if type(name) is str and 0 < len(name) <= 256 and name.strip() else None


def permission_context(rows, pid):
    chrome = native(rows)
    applications = [row for row in chrome if row["role"] == "application"]
    frames = [row for row in chrome if row["role"] == "frame" and VISIBLE <= row["states"]]
    if len(applications) != 1 or len(frames) != 1:
        return None
    app, frame = applications[0], frames[0]
    if (app.get("registration") is None or any(row.get("owner") != pid or not row.get("path")
            or not row.get("native_path") for row in (app, frame)) or not picker_descendant(frame, app)
            or not frame.get("caption", "").endswith("Mozilla Firefox")):
        return None
    return app["registration"], native_identity(app), native_identity(frame), frame["caption"]


def has_permission_mark(row, mark):
    return mark in row.get("permission_marks", ())


def native_permission_marks(node, *, evidence=None):
    """Keep only closed structural markers from the stock Firefox prompt."""
    if evidence is not None:
        evidence["permission_attributes"] = "unreadable"
    try:
        raw = node.getAttributes()
    except ACCESS_ERRORS:
        return frozenset()
    if isinstance(raw, (tuple, list)):
        entries = [item.split(":", 1) for item in raw if isinstance(item, str) and ":" in item]
        complete = len(entries) == len(raw) and all(key for key, _ in entries)
    elif isinstance(raw, dict):
        entries = list(raw.items())
        complete = all(isinstance(key, str) and key and isinstance(value, str) for key, value in entries)
    else:
        if evidence is not None:
            evidence["permission_attributes"] = "malformed"
        return frozenset()
    if evidence is not None:
        keys = [name for name, _ in entries]
        structural = [name for name in keys if name in ("id", "tag", "class")]
        duplicate = len(set(keys)) != len(keys)
        evidence["permission_marks_complete"] = complete and len(set(structural)) == len(structural)
        if not complete:
            evidence["permission_attributes"] = "malformed"
        elif duplicate:
            evidence["permission_attributes"] = "duplicate"
        else:
            evidence["permission_attributes"] = "complete-unmarked"

    def exact(key):
        values = [value for name, value in entries if name == key and isinstance(value, str)]
        return values[0] if len(values) == 1 else ""

    node_id, tag, raw_classes = exact("id"), exact("tag"), exact("class")
    classes = raw_classes.split()
    marks = set()
    ids = {
        "addon-webext-permissions-notification": "notification",
        "addon-webext-perm-list-required": "permissions",
        "addon-webext-perm-list-data-collection": "collection",
    }
    if node_id in ids:
        marks.add(ids[node_id])
    if "popup-notification-description" in classes:
        marks.add("caption")
    if tag == "description":
        marks.add("description")
    if tag == "li":
        marks.add("list-item")
    if tag == "moz-button":
        marks.add("button-host")
        if "popup-notification-primary-button" in classes:
            marks.add("allow")
        if "popup-notification-secondary-button" in classes:
            marks.add("deny")
    if tag == "button" and node_id == "main-button":
        marks.add("inner-button")
    elif node_id == "main-button":
        marks.add("contradictory")
    if tag != "moz-button" and {"popup-notification-primary-button",
                                "popup-notification-secondary-button"}.intersection(classes):
        marks.add("contradictory")
    if (evidence is not None and evidence["permission_attributes"] == "complete-unmarked"
            and "notification" in marks):
        evidence["permission_attributes"] = "complete-marked"
    if evidence is not None and (permission_menu_candidate(evidence) or any(
            isinstance(value, str) and (name == "tag" and value == "menupopup"
                                      or name == "class" and PERMISSION_MENU_CLASS in value.split())
            for name, value in entries)):
        menu_attributes = "exact"
        if evidence["permission_attributes"] != "complete-unmarked" or marks:
            menu_attributes = "attributes"
        elif tag != "menupopup":
            menu_attributes = "tag"
        elif raw_classes != PERMISSION_MENU_CLASS:
            menu_attributes = "class"
        evidence["permission_menu_attributes"] = menu_attributes
    return frozenset(marks)


def native_permission_fragments(chrome):
    names = (*PERMISSION_LABELS, *PERMISSION_ITEMS, *PERMISSION_ACTIONS, PERMISSION_CAPTION_SUFFIX)
    relevant = [row for row in chrome if any(role == "notification" for role, _ in row["ancestors"])
                and caption_values(row).intersection(names)]
    visible = [row for row in chrome if "VISIBLE" in row["states"]
               and caption_values(row).intersection(names)]
    return relevant, visible


def permission_interactive(row):
    return row["role"] in PERMISSION_INTERACTIVE_ROLES or bool(row["states"] & PERMISSION_INTERACTIVE_STATES)


def stock_permission_caption(scope, reject):
    descriptions = [row for row in scope if has_permission_mark(row, "caption")]
    if not descriptions:
        descriptions = [row for row in scope if has_permission_mark(row, "description")
                        and (PERMISSION_CAPTION in caption_values(row) or any(
                            picker_descendant(child, row) and caption_values(child) & {ADDON, PERMISSION_CAPTION_SUFFIX}
                            for child in scope))]
    if len(descriptions) > 1:
        reject("duplicates")
    caption_roles = {*PERMISSION_PROMPT_ROLES, "text", "static", "section", "paragraph"}
    matching = [row for row in scope if row["role"] in caption_roles and PERMISSION_CAPTION in caption_values(row)]
    if not descriptions:
        for row in matching:
            if caption_values(row) != {PERMISSION_CAPTION}:
                reject("wording-conflict", row, "value", "caption", "anchor")
        return matching, []
    description = descriptions[0]
    if any(row is not description and not picker_descendant(row, description) for row in matching):
        reject("duplicates")
    descendants = [row for row in scope if picker_descendant(row, description)]
    for row in (description, *descendants):
        if permission_interactive(row):
            reject("wording-conflict", row, "interactive", "caption",
                   "anchor" if row is description else "descendant")
    rows = [row for row in descendants if caption_values(row)]
    # The XUL description may report one flattened string, or the exact
    # bold add-on name and its following localized suffix as separate rows.
    full = {PERMISSION_CAPTION}
    words = caption_values(description)
    if words and words != full:
        reject("wording-conflict", description, "value", "caption", "anchor")
    pieces = ({ADDON}, {PERMISSION_CAPTION_SUFFIX})
    for row in rows:
        if caption_values(row) not in (*pieces, full):
            reject("wording-conflict", row, "value", "caption", "descendant")
    split = [row for row in rows if caption_values(row) in pieces]
    if split:
        expected = [next(iter(part)) for part in pieces]
        ordered = sorted(split, key=lambda row: row["path"])
        values = [next(iter(caption_values(row))) for row in ordered]
        if values != expected:
            if all(word in expected for word in values) and len(values) == len(set(values)) < len(expected):
                return [], []
            index = next(index for index, value in enumerate(values)
                         if index >= len(expected) or value != expected[index])
            reject("wording-conflict", ordered[index], "order", "caption", "descendant")
    if not (words or split or matching):
        return [], []
    return [description], rows


def stock_permission_wording(scope, reject):
    caption, evidence = stock_permission_caption(scope, reject)
    headings = [[row for row in scope if row["role"] in ("heading", "label", "section", "static", "text")
                 and title in caption_values(row)] for title in PERMISSION_LABELS[1:3]]
    for owner, title, matches in zip(("permissions-heading", "collection-heading"),
                                     PERMISSION_LABELS[1:3], headings, strict=True):
        for heading in matches:
            for row in scope:
                if row is heading or picker_descendant(row, heading):
                    interactive = permission_interactive(row)
                    if interactive or not caption_values(row) <= {title}:
                        reject("wording-conflict", row, "interactive" if interactive else "value", owner,
                               "anchor" if row is heading else "descendant")

    if any(has_permission_mark(row, "permissions") and has_permission_mark(row, "collection") for row in scope):
        reject("permissions")
    items = [row for row in scope if (has_permission_mark(row, "list-item") or row["role"] == "list item")
             and (caption_values(row) or VISIBLE <= row["states"])]
    groups = []
    observed_lists = []
    for mark, word in zip(("permissions", "collection"), PERMISSION_ITEMS, strict=True):
        matches = [item for item in items if {text.removeprefix("• ") for text in caption_values(item)} == {word}]
        lists = [row for row in scope if has_permission_mark(row, mark)]
        if not lists:
            lists = [row for row in scope if row["role"] == "list" and
                     not (has_permission_mark(row, "permissions") or has_permission_mark(row, "collection")) and
                     any(picker_descendant(item, row) for item in matches)]
        if len(lists) > 1 or any(not picker_descendant(item, lists[0]) for item in matches if lists):
            reject("permissions")
        if any(not has_permission_mark(item, "list-item") and word in caption_values(item) and not lists
               for item in matches):
            reject("permissions")
        if lists:
            container = lists[0]
            contents = [row for row in scope if row is container or picker_descendant(row, container)]
        else:
            contents = [row for row in scope if any(row is item or picker_descendant(row, item) for item in matches)]
        for row in contents:
            words = caption_values(row)
            on_item = any(row is item or picker_descendant(row, item) or picker_descendant(item, row)
                          for item in matches)
            if permission_interactive(row) or words and (not on_item or not words <= {word, "• " + word, "•"}):
                reject("permissions")
            if words and VISIBLE <= row["states"] and row not in matches and row not in lists:
                evidence.append(row)
        groups.append(matches)
        observed_lists.extend(lists)
    if any(item not in (*groups[0], *groups[1]) for item in items):
        reject("permissions")
    if all(len(matches) == 1 for matches in (*headings, *groups)):
        paths = [matches[0]["path"] for matches in (headings[0], groups[0], headings[1], groups[1])]
        if paths != sorted(paths):
            reject("permissions")
    return [caption, *headings, *groups], [*evidence, *observed_lists]


def stock_permission_buttons(scope, reject, panel_choices=()):
    if any(has_permission_mark(row, "deny") and has_permission_mark(row, "allow") for row in scope):
        reject("duplicates")
    result, witnesses = [], []
    for index, (label, mark) in enumerate(zip(PERMISSION_ACTIONS, ("deny", "allow"), strict=True)):
        choices = [row for row in scope if row["role"] in BUTTONS and label in caption_values(row)]
        for row in choices:
            if caption_values(row) != {label}:
                position = "container" if has_permission_mark(row, "button-host") else "anchor"
                reject("wording-conflict", row, "value", mark, position)
        if panel_choices:
            # Preserve the actual unnamed row in the structural comparisons.
            choice = panel_choices[index]
            if choice["permission_choice_name"] == "" and not any(row is choice for row in choices):
                choices.append(choice)
        wrappers = [row for row in scope if has_permission_mark(row, "button-host") and has_permission_mark(row, mark)]
        if wrappers:
            if len(wrappers) != 1:
                reject("duplicates")
            wrapper = wrappers[0]
            words = caption_values(wrapper)
            if words and words != {label}:
                reject("wording-conflict", wrapper, "value", mark, "container")
            direct = [row for row in choices if picker_descendant(row, wrapper)]
            if len(direct) > 1 or any(row is not wrapper and row not in direct for row in choices):
                reject("duplicates")
            if direct:
                if (not has_permission_mark(direct[0], "inner-button")
                        or not typed_bounds(wrapper["rect"], positive=True)
                        or not typed_bounds(direct[0]["rect"], positive=True)
                        or not in_view(direct[0], wrapper["rect"])):
                    reject("duplicates")
            if any(child not in direct and permission_interactive(child) and VISIBLE <= child["states"]
                   and picker_descendant(child, wrapper) for child in scope):
                reject("duplicates")
            choices = direct
            witnesses.append(wrapper)
        result.append(choices)
    return result, witnesses


def panel_description(row):
    description = row["description"]
    return {description} if description.replace("\ufffc", "").strip() else set()


def panel_extras(scope, choices, button_hosts, viewport, wording=()):
    """Recognize only passive inner labels and one separate stock help link."""
    decisions = (*choices, *button_hosts)
    help_links = []
    labels = set()
    for row in scope:
        if row in decisions:
            continue
        visible = VISIBLE <= row["states"]
        visibility = "visible" if visible else "hidden"
        words = caption_values(row)
        description = panel_description(row)
        if row["role"] == "link":
            require(visible and words == {"Learn more"} and not description and not row.get("permission_marks")
                    and not (row["states"] & {"ACTIVE", "FOCUSED", "SELECTED", "EDITABLE"})
                    and not any(descends(other, row) for other in scope), "extra-link-" + visibility)
            require(not any(row is anchor or picker_descendant(row, anchor)
                            for anchor in (*decisions, *wording)), "help-placement")
            require(typed_bounds(row["rect"], positive=True) and in_view(row, viewport)
                    and all(typed_bounds(anchor["rect"], positive=True)
                            and not permission_rectangles_overlap(row, anchor) for anchor in decisions),
                    "help-geometry")
            require(not help_links, "help-duplicate")
            help_links.append(row)
        elif row["role"] in BUTTON_ROLES:
            raise CheckFailure("extra-control-" + visibility)
        elif permission_interactive(row) or {"ACTIVE", "FOCUSED"} & row["states"]:
            raise CheckFailure("extra-action-" + visibility)
        elif (words | description).intersection(PERMISSION_ACTIONS):
            owners = [target for target, label in zip(choices, PERMISSION_ACTIONS, strict=True)
                      if picker_descendant(row, target) and words == {label} and description <= {label}]
            require(visible and row["role"] in ("text", "static", "label") and not row.get("permission_marks")
                    and typed_bounds(row["rect"], positive=True) and in_view(row, viewport)
                    and len(owners) == 1, "extra-label-" + visibility)
            target = owners[0]
            opposite = [anchor for anchor in decisions if anchor is not target and not picker_descendant(target, anchor)]
            require(typed_bounds(target["rect"], positive=True) and in_view(row, target["rect"])
                    and len(opposite) == 2 and all(typed_bounds(anchor["rect"], positive=True)
                                                  and not permission_rectangles_overlap(row, anchor)
                                                  for anchor in opposite), "label-geometry")
            owner = native_identity(target)
            require(owner not in labels, "label-duplicate")
            labels.add(owner)
    return help_links


PANEL_WORDING_VALUES = {
    PERMISSION_CAPTION: "c", ADDON: "a", PERMISSION_CAPTION_SUFFIX: "s",
    PERMISSION_LABELS[1]: "p", PERMISSION_LABELS[2]: "q",
    PERMISSION_ITEMS[0]: "i", PERMISSION_ITEMS[1]: "j",
    PERMISSION_LABELS[3]: "I", PERMISSION_LABELS[4]: "J", "•": "b",
    "Deny": "d", "Allow": "l", "Learn more": "h",
}
PANEL_WORDING_ROLES = {
    **{role: role for role in ("notification", "link", "heading", "label", "paragraph", "static", "text", "list")},
    **dict.fromkeys(("panel", "section", "grouping", "filler"), "container"),
    **dict.fromkeys(BUTTON_ROLES, "button"),
    **dict.fromkeys(("image", "icon"), "graphic"),
    "list item": "list-item",
}


def describe_wording_blocker(row, comparison, owner, position):
    """Keep the one failed comparison and its three independently matched fields."""
    values = (row["name"], row["text"], row["description"])
    fields = "".join(PANEL_WORDING_VALUES.get(value, "u") if value.replace("\ufffc", "").strip() else "_"
                     for value in values)
    role = PANEL_WORDING_ROLES.get(row["role"], "other")
    visibility = "visible" if VISIBLE <= row["states"] else "hidden"
    return ".".join((comparison, owner, position, role, visibility, fields))


def panel_wording(scope, root, panel, observed, witnesses, button_hosts, viewport, wording_blocker, menu):
    """Attribute every native word to its one verified place in the question."""
    caption, permissions_heading, collection_heading, *remainder = observed
    permission, collection, deny, allow = remainder
    wording = [
        ("caption", caption, (), {PERMISSION_CAPTION, ADDON, PERMISSION_CAPTION_SUFFIX}),
        ("permissions-heading", permissions_heading, (), {PERMISSION_LABELS[1]}),
        ("collection-heading", collection_heading, (), {PERMISSION_LABELS[2]}),
    ]
    for owner, item, word in zip(("permission-item", "collection-item"), (permission, collection),
                                 PERMISSION_ITEMS, strict=True):
        # The list may repeat the item or its bullet. Never let a peer leaf
        # borrow the verified item's wording from elsewhere in the branch.
        lists = [row for row in witnesses if picker_descendant(item, row)
                 and (row["role"] == "list" or has_permission_mark(row, "permissions")
                      or has_permission_mark(row, "collection"))]
        list_ancestors = [row for row in scope if picker_descendant(item, row)
                          and any(row is container or picker_descendant(row, container) for container in lists)]
        wording.append((owner, item, list_ancestors, {word, "• " + word, "•"}))
    for target, label, mark in zip((deny, allow), PERMISSION_ACTIONS, ("deny", "allow"), strict=True):
        hosts = [row for row in button_hosts if has_permission_mark(row, mark)]
        wording.append((mark, target, hosts, {label}))

    try:
        help_links = panel_extras(scope, (deny, allow), button_hosts, viewport, (*observed[:-2], *witnesses))
    except CheckFailure as failed:
        return failed.reason
    for row in scope:
        if row in help_links or menu is not None and native_identity(row) == menu.identity:
            continue
        values = caption_values(row) | panel_description(row)
        if not values:
            continue
        if native_identity(row) == panel:
            allowed = [("panel", row, {ADDON, PERMISSION_CAPTION})]
        else:
            allowed = [(owner, anchor, words) for owner, anchor, related, words in wording
                       if row is anchor or picker_descendant(row, anchor) or any(row is peer for peer in related)]
        if len(allowed) != 1 or not values <= allowed[0][2]:
            if wording_blocker is not None:
                if len(allowed) == 1:
                    owner, anchor, _ = allowed[0]
                    position = "anchor" if row is anchor else (
                        "descendant" if picker_descendant(row, anchor) else "container")
                elif allowed:
                    owner, position = "ambiguous", "overlap"
                else:
                    owner, position = "unassigned", "outside-panel"
                    panel_row = next((item for item in scope if native_identity(item) == panel), root)
                    if picker_descendant(row, panel_row):
                        position = "panel-child" if row["path"][:-1] == panel_row["path"] else "panel-descendant"
                wording_blocker.append(describe_wording_blocker(row, "attribution", owner, position))
            return "wording-conflict"
        if not VISIBLE <= row["states"]:
            return "wording-hidden"
    return None


def permission_rectangles_overlap(left, right):
    left_x, left_y, left_width, left_height = left["rect"]
    right_x, right_y, right_width, right_height = right["rect"]
    return (max(left_x, right_x) < min(left_x + left_width, right_x + right_width)
            and max(left_y, right_y) < min(left_y + left_height, right_y + right_height))


def disputed_permission_window(chrome, context):
    frame = next(row for row in chrome if native_identity(row) == context[2])
    return (any(row["role"] in ("dialog", "file chooser") and
                {"VISIBLE", "SHOWING", "ACTIVE", "FOCUSED"} & row["states"] for row in chrome)
            or any(row is not frame and row["role"] == "frame" and
                   {"ACTIVE", "FOCUSED"} & row["states"] for row in chrome))


def permission_offer(rows, viewport, pid, prior=None, *, detailed=False, baseline=None, allow_delegated_menu=False,
                     diagnose_menu_action=False):
    """Classify one current native notification, retaining no inferred answer."""
    def refusal(detail):
        return ("firefox-permission-offer-" + detail if detailed else PERMISSION_OFFER_AMBIGUOUS), None

    context = permission_context(rows, pid)
    if context is None:
        return refusal("context")
    if prior is not None and context != prior.context:
        return PERMISSION_OFFER_CHANGED, None
    chrome = native(rows)
    if disputed_permission_window(chrome, context):
        return refusal("window")
    notifications = [row for row in chrome if row["role"] == "notification"]
    pair = None
    panel_choices = ()
    paired_return = prior is not None and prior.pair is not None
    if baseline is not None and (len(notifications) > 1 or paired_return):
        try:
            pair, paired_question, panel_choices = paired_permission_surface(
                rows, context, pid, notifications, baseline, prior, viewport, detailed=detailed,
                allow_delegated_menu=allow_delegated_menu, diagnose_menu_action=diagnose_menu_action)
        except CheckFailure as failed:
            return failed.reason, None
        if paired_question is None:
            return "paired-departed", pair
    elif paired_return:
        return "firefox-permission-offer-paired-baseline", None
    candidates = permission_candidates(chrome, notifications if pair is None else [paired_question], prior)
    if pair is not None:
        if candidates != [paired_question]:
            if detailed and prior is None:
                reason = refused_pair_diagnostic(rows, context, pid, viewport, paired_question,
                                                 pair.tree, topology=True, outside=False)
                return reason, None
            return refusal("paired-question")
    if len(candidates) > 1:
        return refusal("notifications")
    if not candidates:
        return refusal("fragments") if any(native_permission_fragments(chrome)) else ("absent", None)
    root = candidates[0]
    stock = has_permission_mark(root, "notification") or pair is not None and pair.panel is not None
    if baseline is not None and pair is None and native_identity(root)[1:] != baseline[0].identity[1:]:
        return refusal("paired-baseline")
    if any(row.get("permission_choice_text", ()) is None for row in chrome if picker_descendant(row, root)):
        return FIREFOX_PERMISSION_CHOICE_PREFIX + "witness", None
    # A marked root does not supply the shell proof from the independent panel
    # check. Keep its menu-free route but refuse any unbound native menu.
    menu = pair.menu if pair is not None else None
    frame_path = context[2][0]
    for row in chrome:
        if not permission_menu_candidate(row):
            continue
        under_question = row is root or descends(row, root)
        read_as_notification_menu = ("permission_menu_failure" in row or "permission_menu_interfaces" in row)
        if not (under_question or read_as_notification_menu and row["path"][:len(frame_path)] == frame_path):
            continue
        if menu is not None and menu.identity == native_identity(row):
            continue
        if not detailed and prior is None:
            return PERMISSION_OFFER_AMBIGUOUS, None
        failure = row.get("permission_menu_failure")
        if row.get("permission_menu_action") == "delegated":
            failure = FIREFOX_PERMISSION_MENU_PREFIX + "action"
        if isinstance(failure, str) and failure in FIREFOX_PERMISSION_MENU_REFUSALS:
            if diagnose_menu_action and failure == FIREFOX_PERMISSION_MENU_PREFIX + "action":
                try:
                    tree = pair.tree if pair is not None else native_menu_tree(rows, context, pid, failure)
                except CheckFailure:
                    tree = None
                failure = permission_menu_action_refusal(row, rows, root, tree, pid)
            return failure, None
        return FIREFOX_PERMISSION_MENU_PREFIX + "placement", None
    diagnose_panel = pair is not None and pair.panel is not None and detailed and prior is None
    wording_blocker = [] if diagnose_panel else None
    result = permission_presentation(rows, viewport, pid, prior, root, context, pair,
                                     stock=stock, detailed=detailed, wording_blocker=wording_blocker,
                                     panel_choices=panel_choices)
    if diagnose_panel and result[0] not in ("live", PERMISSION_NAMES_PENDING):
        reason = refused_pair_diagnostic(rows, context, pid, viewport, root, pair.tree,
                                         topology=True, outside=False, panel_verdict=result[0],
                                         wording_blocker=wording_blocker)
        return reason, None
    return result


PERMISSION_ACTIVE_STATES = {"SHOWING", "ACTIVE", "FOCUSED"}


def permission_candidates(chrome, notifications, prior):
    relevant, _ = native_permission_fragments(chrome)
    active_rows = [row for row in chrome if PERMISSION_ACTIVE_STATES & row["states"]]
    return [root for root in notifications
            if (prior is not None and root.get("native_path") == prior.notification[1])
            or PERMISSION_ACTIVE_STATES & root["states"]
            or any(picker_descendant(row, root) for row in (*relevant, *active_rows))]


def permission_presentation(rows, viewport, pid, prior, root, context, pair, *,
                            stock, detailed=False, diagnostic_tree=None, wording_blocker=None, panel_choices=()):
    """Use the same presentation comparisons for authorization and passive diagnosis."""
    def refusal(detail):
        return ("firefox-permission-offer-" + detail if detailed else PERMISSION_OFFER_AMBIGUOUS), None

    chrome = native(rows)
    frame = next(row for row in chrome if native_identity(row) == context[2])
    # A native fragment outside the question cannot supply authority or prove absence.
    relevant, visible_fragments = native_permission_fragments(chrome)
    paired_return = prior is not None and prior.pair is not None
    if (root["name"] and (not stock or root["name"] not in (ADDON, PERMISSION_CAPTION))
            or not picker_descendant(root, frame)):
        return refusal("root")
    if any(not (stock and row is root) and not picker_descendant(row, root)
           for row in (*relevant, *visible_fragments)):
        return refusal("fragments")
    scope = [row for row in chrome if picker_descendant(row, root)]
    identities = [native_identity(row) for row in (root, *scope)]
    if (any(not path or not native_path or owner != pid for path, native_path, owner in identities)
            or len({identity[0] for identity in identities}) != len(identities)
            or len({identity[1] for identity in identities}) != len(identities)):
        return refusal("ownership")
    panel = pair.panel if pair is not None else None
    if any(row["role"] in ("dialog", "file chooser", "notification", "document web")
           and native_identity(row) != panel for row in scope):
        return refusal("subtree")
    if any(row["role"] == "list item" and row["name"].startswith("• ")
           and row["name"] not in PERMISSION_LABELS for row in scope):
        return refusal("permissions")
    if prior is not None and native_identity(root) != prior.notification:
        return PERMISSION_OFFER_CHANGED, None
    if stock or diagnostic_tree is not None:
        try:
            tree = diagnostic_tree or native_menu_tree(rows, context, pid, "subtree")
        except CheckFailure:
            return refusal("subtree")
        root_path = root["path"]
        if any(identity[1] != pid for path, identity, _ in tree.nodes
               if path[:len(root_path)] == root_path or root_path[:len(path)] == path):
            return refusal("ownership")

    def incomplete(condition):
        # A partial dismissal is never a new permission request.
        if prior is not None:
            return PERMISSION_PROMPT_UNSETTLED, None
        return "firefox-permission-offer-" + condition, None

    if not (PERMISSION_ACTIVE_STATES & root["states"]) and not any(
            PERMISSION_ACTIVE_STATES & row["states"] for row in scope):
        if paired_return:
            return PERMISSION_PROMPT_UNSETTLED, None
        if prior is not None and all(native_identity(row) in {item[0] for item in prior.evidence}
                                     for row in relevant):
            return PERMISSION_PROMPT_STALE, None
        return incomplete("inactive")

    def reject(detail, row=None, comparison=None, owner=None, position=None):
        if wording_blocker is not None and detail == "wording-conflict":
            wording_blocker.append(describe_wording_blocker(row, comparison, owner, position))
        raise CheckFailure(detail)

    witnesses, button_hosts = [], []
    if stock:
        try:
            content = [row for row in scope if native_identity(row) != panel]
            required, witnesses = stock_permission_wording(content, reject)
            choices, button_hosts = stock_permission_buttons(content, reject, panel_choices)
        except CheckFailure as failed:
            return refusal(failed.reason)
        required.extend(choices)
        witnesses.extend(button_hosts)
    else:
        required = [named(scope, label, PERMISSION_PROMPT_ROLES) for label in PERMISSION_LABELS]
        required += [named(scope, label, BUTTONS) for label in PERMISSION_ACTIONS]
    if any(len(matches) > 1 for matches in required):
        return refusal("duplicates")
    deny_matches, allow_matches = required[-2:]
    extras = [row for row in scope if VISIBLE <= row["states"] and permission_interactive(row)
              and row not in (*deny_matches, *allow_matches, *button_hosts)]
    if any(row["role"] in BUTTONS or caption_values(row).intersection(PERMISSION_ACTIONS) for row in extras):
        return refusal("duplicates")
    for group, kind in ((required[:-2], "wording"), (required[-2:], "choice")):
        if any(len(matches) != 1 for matches in group):
            return incomplete(kind + "-missing")
        if any(not VISIBLE <= matches[0]["states"] for matches in group):
            return incomplete(kind + "-hidden")
    observed = [matches[0] for matches in required]
    if panel is not None:
        wording_failure = panel_wording(scope, root, panel, observed, witnesses, button_hosts, viewport,
                                        wording_blocker, pair.menu)
        if wording_failure == "wording-hidden":
            return incomplete(wording_failure)
        if wording_failure is not None:
            return refusal(wording_failure)
    if not all(row["rect"] and in_view(row, viewport) for row in (*observed, *witnesses)):
        return incomplete("clipped")
    if not all(ENABLED <= row["states"] for row in observed[-2:]):
        return incomplete("disabled")
    if not VISIBLE <= root["states"]:
        return incomplete("container")
    deny = [observed[-2], *(row for row in button_hosts if has_permission_mark(row, "deny"))]
    allow = [observed[-1], *(row for row in button_hosts if has_permission_mark(row, "allow"))]
    if any(permission_rectangles_overlap(left, right) for left in deny for right in allow):
        return refusal("overlap")
    if any(not typed_bounds(row["rect"], positive=True) or
           any(permission_rectangles_overlap(row, target) for target in (*deny, *allow)) for row in extras):
        return refusal("overlap")
    if diagnostic_tree is not None:
        return "eligible", None
    # Bind the whole native notification for both presentations. Even a
    # harmless non-overlapping link must survive the independent reread.
    retained = sorted(scope, key=lambda row: row["path"])
    evidence = tuple(permission_row_evidence(row) for row in (root, *retained))
    choices = tuple((native_identity(row), row["permission_choice_name"], row["permission_choice_action"])
                    for row in panel_choices)
    notification = native_identity(root)
    if any(not name for _, name, _ in choices):
        return PERMISSION_NAMES_PENDING, PendingPermissionNames(context, notification, evidence, pair, choices)
    return "live", PermissionOffer(context, notification, evidence, observed[-1], pair, choices)


def permission_row_evidence(row):
    return (native_identity(row), row["role"], row["name"], frozenset(row["states"]), row["rect"],
            row["text"], row["description"], row.get("permission_marks"), row.get("permission_attributes"),
            row.get("permission_choice_text"))


def complete_offer_parts(offer):
    """Compare only the known representations already held by a live offer."""
    parts = {}

    def known(condition):
        if not condition:
            raise ValueError("unclassified native permission evidence")

    def index(path):
        return isinstance(path, tuple) and bool(path) and all(type(item) is int and item >= 0 for item in path)

    def identity(item):
        path, address, owner = item
        known(index(path) and isinstance(address, str) and address.startswith("/") and type(owner) is int and owner > 0)

    def states(item):
        known(isinstance(item, (set, frozenset)) and item <= set(STATES))
        return item - {"FOCUSED"}, "FOCUSED" in item

    def bounds(rect):
        known(rect is None or typed_bounds(rect) or no_layout_bounds(rect))
        return rect

    def ancestry(items):
        known(isinstance(items, tuple))
        roles, names = [], []
        for role, name in items:
            known(isinstance(role, str) and bool(role) and isinstance(name, str))
            roles.append(role)
            names.append(name)
        return tuple(roles), tuple(names)

    def put(key, *, topology=(), wording=(), eligibility=(), focus=(), geometry=(), evidence=()):
        known(key not in parts)
        parts[key] = (topology, wording, eligibility, focus, geometry, evidence)

    known(isinstance(offer, PermissionOffer))
    registration, application, frame, caption = offer.context
    for item in (application, frame, offer.notification):
        identity(item)
    known(isinstance(caption, str))
    put("context", topology=(registration, application, frame, offer.notification), wording=caption)

    rows = {}
    seen_identities = set()
    known(isinstance(offer.evidence, tuple) and bool(offer.evidence))
    known(offer.evidence[0][0] == offer.notification)
    for row in offer.evidence:
        node, role, name, flags, rect, text, description, marks, attributes, choice_text = row
        identity(node)
        path, _, owner = node
        known(isinstance(row, tuple) and path not in rows and node[1:] not in seen_identities
              and owner == frame[2] and all(isinstance(value, str) for value in (role, name, text, description)))
        known(path[:len(offer.notification[0])] == offer.notification[0])
        rows[path] = row
        seen_identities.add(node[1:])
        eligibility, focused = states(flags)
        interfaces, raw_choice = None, None
        if choice_text is not None:
            interfaces, raw_choice = choice_text
            known(isinstance(choice_text, tuple) and isinstance(interfaces, frozenset)
                  and (raw_choice is None or isinstance(raw_choice, str)))
        put(("row", path), topology=(node, role), wording=(name, text, description, raw_choice),
            eligibility=eligibility, focus=focused, geometry=bounds(rect), evidence=(marks, attributes, interfaces))
    known(list(rows) == sorted(rows))

    target = offer.target
    required = {"path", "native_path", "owner", "role", "name", "ancestors", "states", "rect", "text", "description"}
    optional = {"permission_marks", "permission_attributes", "permission_marks_complete",
                "permission_choice_name", "permission_choice_action", "permission_choice_text"}
    known(isinstance(target, dict) and required <= target.keys() <= required | optional)
    path = target["path"]
    repeated = permission_row_evidence(target)
    known(path in rows and rows[path] == repeated and target["role"] in BUTTONS)
    roles, names = ancestry(target["ancestors"])
    known(len(roles) == len(path) - 1)
    for length in range(1, len(path)):
        if path[:length] in rows:
            known(rows[path[:length]][1:3] == (roles[length - 1], names[length - 1]))
    put("target", topology=(repeated[0], roles), wording=(names, target.get("permission_choice_name"),
        target.get("permission_choice_action")), evidence=(target.keys() & optional, target.get("permission_marks_complete")))

    known(isinstance(offer.choices, tuple))
    known(not offer.choices or tuple(choice[1] for choice in offer.choices) == PERMISSION_ACTIONS)
    for node, name, action in offer.choices:
        identity(node)
        row = rows.get(node[0])
        known(row is not None and row[0] == node and row[1] in BUTTONS
              and name in PERMISSION_ACTIONS and action in ("press", "click"))
        if node[0] == path:
            known((name, action) == (target.get("permission_choice_name"), target.get("permission_choice_action")))
        put(("choice", node[0]), topology=node, wording=(name, action))

    if offer.pair is not None:
        known(isinstance(offer.pair, PermissionPair))
        empty, tree, panel, menu = offer.pair
        known(isinstance(empty, EmptyNotification) and isinstance(tree, NativeMenuTree))
        if panel is not None:
            identity(panel)
        identity(empty.identity)
        empty_frame, frame_ancestors, frame_rect = empty.frame
        known(empty_frame == frame)
        empty_roles, empty_names = ancestry(empty.ancestors)
        frame_roles, frame_names = ancestry(frame_ancestors)
        eligibility, focused = states(empty.states)
        put("pair", topology=(empty.identity, empty_roles, frame_roles, panel, tree.selected),
            wording=(empty_names, frame_names), eligibility=eligibility, focus=focused,
            geometry=(bounds(empty.rect), bounds(frame_rect)), evidence=(empty.interfaces, empty.action, empty.layout))
        by_path = {}
        for node_path, vertex, visible in tree.nodes:
            address, owner, role = vertex
            identity((node_path, address, owner))
            known(isinstance(role, str) and bool(role) and type(visible) is bool and node_path not in by_path)
            by_path[node_path] = (vertex, visible)
            put(("pair-tree", node_path), topology=vertex, eligibility=visible)
        known(list(by_path) == sorted(by_path))
        for node, role, _, flags, *_ in rows.values():
            known(by_path.get(node[0]) == ((node[1], node[2], role), VISIBLE <= flags))
        known(by_path.get(empty.identity[0]) == ((empty.identity[1], empty.identity[2], "notification"),
                                                VISIBLE <= empty.states))
        if menu is not None:
            known(isinstance(menu, PermissionMenu))
            identity(menu.identity)
            repeated_menu = rows.get(menu.identity[0])
            known(repeated_menu is not None and repeated_menu[0] == menu.identity
                  and repeated_menu[1] == menu.role and repeated_menu[3] == menu.states)
            eligibility, focused = states(menu.states)
            known(by_path.get(menu.identity[0]) == ((menu.identity[1], menu.identity[2], menu.role),
                                                   VISIBLE <= menu.states))
            put("pair-menu", topology=(menu.identity, menu.role), wording=menu.action,
                eligibility=eligibility, focus=focused, evidence=menu.interfaces)
    return parts


def complete_offer_mismatch(first, second):
    """Report one closed reason for refusing this pair, without any native values."""
    interruption = FirefoxPermissionInterruption
    dimensions = (interruption.COMPLETE_TOPOLOGY, interruption.COMPLETE_WORDING, interruption.COMPLETE_ELIGIBILITY,
                  interruption.COMPLETE_FOCUS, interruption.COMPLETE_GEOMETRY, interruption.COMPLETE_EVIDENCE)
    try:
        left, right = complete_offer_parts(first), complete_offer_parts(second)
        changes = {interruption.COMPLETE_TOPOLOGY} if left.keys() != right.keys() else set()
        for key in left.keys() & right.keys():
            changes.update(dimension for dimension, a, b in zip(dimensions, left[key], right[key], strict=True) if a != b)
    except (AttributeError, IndexError, KeyError, TypeError, ValueError):
        return interruption.COMPLETE_UNCLASSIFIED
    if len(changes) == 1:
        return next(iter(changes))
    if changes == {interruption.COMPLETE_FOCUS, interruption.COMPLETE_GEOMETRY}:
        return interruption.COMPLETE_FOCUS_GEOMETRY
    # Prefer changes to the owner, wording or available actions over presentation.
    for cause, reason in (
        (interruption.COMPLETE_TOPOLOGY, interruption.COMPLETE_MULTIPLE_OWNERS),
        (interruption.COMPLETE_WORDING, interruption.COMPLETE_MULTIPLE_WORDING),
        (interruption.COMPLETE_ELIGIBILITY, interruption.COMPLETE_MULTIPLE_ELIGIBILITY),
        (interruption.COMPLETE_EVIDENCE, interruption.COMPLETE_MULTIPLE_EVIDENCE),
    ):
        if cause in changes:
            return reason
    return interruption.COMPLETE_UNCLASSIFIED


class _PermissionOfferInterruption(CheckFailure):
    def __init__(self, detail: FirefoxPermissionInterruption):
        super().__init__(PERMISSION_OFFER_CHANGED)
        self.detail = detail


def advances_permission_names(previous, current):
    """Keep the entire proof, allowing only an existing empty name to appear."""
    if (previous.context, previous.notification, previous.pair) != (current.context, current.notification, current.pair):
        return False
    if len(previous.choices) != len(current.choices):
        return False
    names = {}
    for (identity, name, action), (new_identity, new_name, new_action) in zip(
            previous.choices, current.choices, strict=True):
        if identity != new_identity or action != new_action or name and name != new_name:
            return False
        names[identity] = new_name
    evidence = tuple((identity, role, names.get(identity, name), *rest)
                     for identity, role, name, *rest in previous.evidence)
    return current.evidence == evidence


def before_native_permission(rows, state):
    """Classify only the native surface, including before the extension opens."""
    if state == "absent":
        return None
    if state == "live":
        raise CheckFailure(PERMISSION_PROMPT_PRESENT)
    if state in FIREFOX_OFFER_DISPUTES:
        raise CheckFailure(state)
    if state not in FIREFOX_PENDING_OFFER:
        reason = state if state in (PERMISSION_OFFER_AMBIGUOUS, PERMISSION_OFFER_CHANGED, PERMISSION_EVIDENCE) else PERMISSION_EVIDENCE
        raise CheckFailure(reason)
    if state == "firefox-permission-offer-inactive":
        raise CheckFailure("firefox-permission-before-inactive")
    if state.startswith("firefox-permission-offer-choice-"):
        raise CheckFailure("firefox-permission-before-partial-choices")
    if not state.startswith("firefox-permission-offer-wording-"):
        raise CheckFailure("firefox-permission-before-incomplete")

    return empty_chrome_surface(rows)


def before_permission(rows, state):
    """Bind the native classification to the current reviewed popup."""
    proof = before_native_permission(rows, state)
    if proof is None:
        return None
    prefix = "firefox-permission-before-"
    root, content = popup(rows)
    require(root is not None, prefix + "popup-missing")
    return proof, reviewed_popup_identity(root, content)


def empty_chrome_surface(rows):
    chrome = native(rows)
    notifications = [row for row in chrome if row["role"] == "notification"]
    require(len(notifications) == 1, PERMISSION_OFFER_AMBIGUOUS)
    return prove_empty_notification(rows, chrome, notifications[0])


def close_notification_inventory(rows, tree, reason):
    notifications = [row for row in native(rows) if row["role"] == "notification"]
    require(sorted((native_identity(row), VISIBLE <= row["states"]) for row in notifications) ==
            [((path, address, owner), visible) for path, (address, owner, role), visible in tree.nodes
             if role == "notification"], reason)
    return notifications


QUIT_PERMISSION_PRESENTATIONS = frozenset({
    QuitNoticeEvidence.PERMISSION_CHOICE_SHOWN, QuitNoticeEvidence.PERMISSION_PRESENTED,
    QuitNoticeEvidence.PERMISSION_HIDDEN_RETIRED, QuitNoticeEvidence.PERMISSION_HIDDEN_UNBOUND,
    QuitNoticeEvidence.PERMISSION_AMBIGUOUS,
})


def quit_notice_retired_descendants(branch, prior, departure):
    # A new wrapper can carry the original children. Prove only the exact
    # connection to the recorded departure, never the wrapper's own history.
    if not departure or len(departure) != 2 or departure[0] != departure[1] or departure[0][0] != prior:
        return False
    expected = {(identity, role, name, frozenset(marks or ()))
                for identity, role, name, _states, _bounds, _text, _description, marks, *_ in prior.evidence
                if identity != prior.notification}
    observed = {(native_identity(row), row["role"], row["name"], frozenset(row.get("permission_marks", ())))
                for row in branch}
    if not expected or observed != expected:
        return False
    addresses = {identity[1:] for identity, *_ in observed}
    return all(not addresses.intersection(identity[:2] for _, identity, _ in tree.nodes)
               for _, tree, _ in departure)


def late_permission_ambiguity(branch, viewport, marks, wording, conflicting):
    ambiguous = QuitNoticeEvidence.PERMISSION_AMBIGUOUS
    if any(row.get("permission_marks_complete") is not True
           or row.get("permission_attributes") not in ("complete-marked", "complete-unmarked") for row in branch):
        return ambiguous
    exact_mark = marks.intersection({"notification", "permissions", "collection"})
    exact_text = wording.intersection((PERMISSION_CAPTION, *PERMISSION_LABELS[-2:], *PERMISSION_ITEMS))
    if not exact_mark and not exact_text:
        shared = marks.intersection({"caption", "description", "list-item", "button-host", "allow", "deny",
                                     "inner-button"})
        return LateQuitNoticeEvidence.SHARED_MARKUP if shared else ambiguous
    if conflicting:
        return LateQuitNoticeEvidence.CONFLICTING_EVIDENCE

    client = {"rect": viewport}
    limits = set()
    for row in branch:
        if not VISIBLE <= row["states"]:
            limits.add(LateQuitNoticeEvidence.PARTIAL_PRESENTATION)
        elif not typed_bounds(row.get("rect"), positive=True):
            limits.add(LateQuitNoticeEvidence.GEOMETRY_UNAVAILABLE)
        elif not quit_contains(row, client):
            limits.add(LateQuitNoticeEvidence.GEOMETRY_OUTSIDE)
    if len(limits) > 1:
        return LateQuitNoticeEvidence.MIXED_EVIDENCE
    return next(iter(limits), ambiguous)


def quit_permission_presentation(branch, notice, chrome, viewport, prior, departure, explain=None):
    ambiguous = QuitNoticeEvidence.PERMISSION_AMBIGUOUS
    if any(row.get("permission_marks_complete") is False
           or row.get("permission_attributes") in ("unreadable", "malformed", "duplicate")
           for row in branch):
        return ambiguous
    presentation_states = VISIBLE | PERMISSION_ACTIVE_STATES | PERMISSION_INTERACTIVE_STATES
    if all(not presentation_states.intersection(row["states"]) for row in branch):
        descendants = [row for row in branch if row is not notice]
        if quit_notice_retired_descendants(descendants, prior, departure):
            return QuitNoticeEvidence.PERMISSION_HIDDEN_RETIRED
        return QuitNoticeEvidence.PERMISSION_HIDDEN_UNBOUND
    client = {"rect": viewport}
    if not all(row.get("rect") is not None and quit_contains(row, client) for row in branch):
        return explain(False) if explain is not None else ambiguous

    choices = []
    labels = set()
    for row in branch:
        values = caption_values(row) | {row["description"].strip()}
        words = values.intersection(PERMISSION_ACTIONS)
        if not words:
            continue
        if row["role"] not in BUTTONS or len(words) != 1 or any(value and value not in words for value in values):
            return explain(True) if explain is not None else ambiguous
        label = next(iter(words))
        if (label in labels or not quit_contains(row, notice)
                or has_permission_mark(row, "allow" if label == "Deny" else "deny")):
            return explain(True) if explain is not None else ambiguous
        labels.add(label)
        choices.append(row)
    other_notices = [row for row in chrome if row is not notice and row["role"] == "notification"
                     and VISIBLE <= row["states"] and typed_bounds(row["rect"], positive=True)]
    other_controls = [row for row in branch if row is not notice and row not in choices
                      and permission_interactive(row)]
    if (any(permission_rectangles_overlap(notice, other) for other in other_notices)
            or any(permission_rectangles_overlap(row, other) for row in choices for other in other_controls)
            or any(permission_rectangles_overlap(row, other)
                   for index, row in enumerate(choices) for other in choices[index + 1:])):
        return explain(True) if explain is not None else ambiguous
    # Selection affordances are exhausted earlier. This read observes the
    # shown control, with no current native action or authority to use it.
    if any(ENABLED <= row["states"] for row in choices):
        return QuitNoticeEvidence.PERMISSION_CHOICE_SHOWN
    return QuitNoticeEvidence.PERMISSION_PRESENTED


def quit_notice_evidence(rows, chrome, tree, notice, owner, viewport, prior, departure, *, late=False):
    # The complete inventory is already held. A row absent from either
    # representation cannot describe an inactive notification.
    branch = [row for row in chrome if row is notice or descends(row, notice)]
    path = notice["path"]
    structured = {(slot, address, pid, role, visible)
                  for slot, (address, pid, role), visible in tree.nodes if slot[:len(path)] == path}
    projected = {(row["path"], row.get("native_path"), row.get("owner"), row["role"], VISIBLE <= row["states"])
                 for row in branch}
    if (not branch or len(projected) != len(branch) or projected != structured
            or any(row.get("owner") != owner or not row.get("native_path") or "DEFUNCT" in row["states"] or
                   row is not notice and not picker_descendant(row, notice) for row in branch)
            or any(picker_descendant(row, notice) and row not in branch for row in rows)):
        return QuitNoticeEvidence.AMBIGUOUS

    marks = set().union(*(row.get("permission_marks", ()) for row in branch))
    if "contradictory" in marks:
        return QuitNoticeEvidence.AMBIGUOUS
    wording = set().union(*(caption_values(row) | {row["description"]} for row in branch))
    if marks or wording.intersection((*PERMISSION_LABELS, *PERMISSION_ITEMS, *PERMISSION_ACTIONS,
                                     PERMISSION_CAPTION, PERMISSION_CAPTION_SUFFIX)):

        def explain(conflicting):
            return late_permission_ambiguity(branch, viewport, marks, wording, conflicting)

        return quit_permission_presentation(branch, notice, chrome, viewport, prior, departure,
                                            explain if late else None)

    interactive = any(permission_interactive(row) or "ACTIVE" in row["states"] for row in branch)
    if (not interactive and len(branch) == 1 and notice.get("empty_native") is True
            and notice.get("permission_marks_complete") is True):
        try:
            prove_empty_notification(rows, chrome, notice)
        except CheckFailure:
            pass
        else:
            return QuitNoticeEvidence.INACTIVE_EMPTY
    if interactive or any(VISIBLE <= row["states"] for row in branch):
        return QuitNoticeEvidence.ACTIVE
    if any(word.replace("\ufffc", "").strip() for word in wording):
        return QuitNoticeEvidence.RETAINED
    return QuitNoticeEvidence.AMBIGUOUS


def require_no_retired_permission_branch(tree, prior, empty, reason):
    retired = {identity[1:] for identity, *_ in prior.evidence}
    if empty is not None:
        retired.discard(empty.identity[1:])
    require(not retired.intersection(identity[:2] for _, identity, _ in tree.nodes), reason)


def permission_rows_at(rows, desktop_index):
    """Rebase only the desktop enumeration index of the verified application."""
    def path_at(path):
        return (desktop_index, *path[1:])

    projected = []
    for row in rows:
        current = dict(row, path=path_at(row["path"]))
        if "native_tree" in current:
            current["native_tree"] = tuple((path_at(path), *proof) for path, *proof in current["native_tree"])
        if "empty_frame" in current:
            (path, address, owner), *frame = current["empty_frame"]
            current["empty_frame"] = ((path_at(path), address, owner), *frame)
        projected.append(current)
    return projected


def prove_empty_notification(rows, chrome, notice):
    nested = [row for row in rows if picker_descendant(row, notice)]
    if any(row["name"] in PERMISSION_LABELS for row in nested):
        raise CheckFailure("firefox-permission-before-partial-wording")
    if any(row["name"] in ("Deny", "Allow") for row in nested):
        raise CheckFailure("firefox-permission-before-partial-choices")
    require(not nested, "firefox-permission-before-other-content")
    diagnostic = notice.get("empty_native_reason")
    reason = diagnostic if isinstance(diagnostic, str) and diagnostic in FIREFOX_EMPTY_NATIVE_REASONS else "firefox-permission-before-empty-unconfirmed"
    require(notice.get("empty_native") is True and diagnostic is None, reason)
    prefix = "firefox-permission-before-"
    require(VISIBLE <= notice["states"], prefix + "empty-visibility")
    require(not notice["states"] & {"ACTIVE", "FOCUSED", "FOCUSABLE", "SELECTED", "EDITABLE"}, prefix + "empty-focus")
    frames = [row for row in chrome if row["role"] == "frame" and VISIBLE <= row["states"]
              and picker_descendant(notice, row)]
    require(len(frames) == 1, _EmptyGeometryContext("frame"))
    require(frames[0].get("owner") == notice.get("owner"), _EmptyGeometryContext("frame-owner"))
    frame = frames[0]
    require(typed_bounds(frame["rect"], positive=True), prefix + "empty-frame-geometry")
    frame_proof = empty_frame_proof(frame)
    rect = notice["rect"]
    if no_layout_bounds(rect):
        require(notice.get("empty_layout") == "no-layout", prefix + "empty-geometry")
        require("Component" in (notice.get("empty_interfaces") or ()), prefix + "empty-geometry-interface")
        require(notice.get("empty_frame") == frame_proof, prefix + "empty-frame-geometry")
        layout = "no-layout"
    else:
        require(typed_bounds(rect), prefix + "empty-geometry")
        require("empty_layout" not in notice and "empty_frame" not in notice, prefix + "empty-geometry-changed")
        layout = "bounds"
    require(not notice["name"], prefix + "empty-presentation-name")
    require(not notice["text"], prefix + "empty-presentation-text")
    require(not notice["description"], prefix + "empty-presentation-description")
    action = notice.get("empty_action")
    require(action in ("none", "ancestor"), prefix + "empty-action")
    return EmptyNotification(native_identity(notice), notice["ancestors"], frozenset(notice["states"]), rect,
                             notice.get("empty_interfaces"), action, layout, frame_proof)


def preopen_reason(phase, detail):
    reason = f"firefox-permission-preopen-{phase}-{detail}"
    require(reason in FIREFOX_PREOPEN, "firefox-permission-evidence")
    return reason


def return_menu_reason(detail):
    reason = f"firefox-permission-return-menu-{detail}"
    require(reason in FIREFOX_RETURN_MENU, PERMISSION_EVIDENCE)
    return reason


def preopen_difference(before, after):
    """Explain an exact baseline mismatch without accepting any changed field."""
    if before is None:
        return "baseline"
    old_context, old_notice = before
    new_context, new_notice = after
    if old_context[3] != new_context[3]:
        return "caption-changed"
    if old_context[0] != new_context[0]:
        return "registration-changed"
    if (old_notice is None) != (new_notice is None):
        return "presence-changed"
    old_identities, new_identities = old_context[1:3], new_context[1:3]
    if old_notice is not None:
        old_identities = (*old_identities, old_notice.identity)
        new_identities = (*new_identities, new_notice.identity)
    if any(old[1:] != new[1:] for old, new in zip(old_identities, new_identities)):
        return "object-changed"
    if any(old[0] != new[0] for old, new in zip(old_identities, new_identities)):
        return "traversal-changed"
    return "presentation-changed"



# A menu or popup may insert a sibling before the original notification. These
# records contain only native chrome topology, stopping at web documents.
NativeMenuTree = namedtuple("NativeMenuTree", "nodes selected")
NativeMenuChoice = namedtuple("NativeMenuChoice", "tree branch title action status")
MENU_TITLE = "Extensions"
MENU_TITLE_LEAF_ROLES = {"label", "static", "text"}
MENU_TITLE_TAG_ROLES = MENU_TITLE_LEAF_ROLES | {"heading", "panel", "section", "grouping", "filler"}
MENU_INTERACTIVE_STATES = {"ACTIVE", "FOCUSED", "FOCUSABLE", "EDITABLE"}
MENU_BRANCH_ROLES = {"panel", "menu", "popup menu", "section", "grouping", "filler"}
MENU_STRUCTURAL_ROLES = {"panel", "section", "grouping", "filler", "tool bar", "scroll pane", "viewport"}
MENU_STATUS_ROLES = {"label", "static", "text"}
FRESH_SITE_STATUS = frozenset({"Permission needed to read and change data", "Run for this visit only"})
TEMPORARY_SITE_STATUS = "Can read and change data for this visit"


def native_menu_tree(rows, context, pid, reason, *, selection_reason=None, allow_unselected=False):
    frame = next((row for row in native(rows) if native_identity(row) == context[2]), None)
    require(frame is not None, reason)
    entries = frame.get("native_tree")
    require(isinstance(entries, tuple) and entries, reason)
    nodes = {}
    identities = set()
    root = frame["path"]
    children = {}
    for entry in entries:
        require(isinstance(entry, tuple) and len(entry) == 5, reason)
        path, address, owner, role, visible = entry
        require(isinstance(path, tuple) and path[:len(root)] == root
                and all(type(index) is int and index >= 0 for index in path)
                and isinstance(address, str) and address and type(owner) is int and owner > 0
                and isinstance(role, str) and role and type(visible) is bool, reason)
        identity = (address, owner, role)
        require(path not in nodes and (address, owner) not in identities, reason)
        nodes[path] = (identity, visible)
        identities.add((address, owner))
        if path != root:
            children.setdefault(path[:-1], []).append(path[-1])
    require(root in nodes and nodes[root] == ((context[2][1], pid, "frame"), True), reason)
    for parent, positions in children.items():
        require(parent in nodes and sorted(positions) == list(range(len(positions))), reason)
    require(list(nodes) == sorted(nodes), reason)
    tree_rows = [row for row in native(rows) if row is frame or descends(row, frame)]
    by_path = {row["path"]: row for row in tree_rows}
    require(len(by_path) == len(tree_rows), reason)
    for row in tree_rows:
        require(row["path"] in nodes and nodes[row["path"]] ==
                ((row.get("native_path"), row.get("owner"), row["role"]), VISIBLE <= row["states"]), reason)
        parents = row["ancestors"]
        require(len(parents) == len(row["path"]) - 1, reason)
        for ancestor in range(len(root), len(row["path"])):
            path = row["path"][:ancestor]
            parent = by_path.get(path)
            require(path in nodes and nodes[path][0][2] == parents[ancestor - 1][0]
                    and (parent is None or parents[ancestor - 1] == (parent["role"], parent["name"])), reason)
    tabs = [row for row in tree_rows if row["role"] == "page tab" and "SELECTED" in row["states"]
            and VISIBLE <= row["states"]]
    if tabs or not allow_unselected:
        require(len(tabs) == 1 and tabs[0]["owner"] == pid and tabs[0]["name"] == TITLE,
                selection_reason or reason)
    return NativeMenuTree(tuple((path, identity, visible) for path, (identity, visible) in nodes.items()),
                          nodes[tabs[0]["path"]][0] if tabs else None)


def native_tab_inventory(tree):
    return frozenset(identity for _, identity, _ in tree.nodes if identity[2] == "page tab")


def reduced_quit_refusal(original, selected, omitted, retained):
    """Classify the first reduced warning from its held tab evidence only."""
    prefix = "firefox-close-after-tab-reduced-"
    if selected is None:
        return prefix + "unselected"
    if selected != original:
        return prefix + "changed"
    combined = set()
    allowed = VISIBLE | {"SELECTED"}
    for identity in omitted:
        flags = retained.get(identity)
        if not isinstance(flags, frozenset) or not flags <= allowed:
            return prefix + "question"
        combined.update(flags)
    if "SELECTED" in combined:
        return prefix + "selected"
    if combined == VISIBLE:
        return prefix + "visible-showing"
    if "VISIBLE" in combined:
        return prefix + "visible"
    if "SHOWING" in combined:
        return prefix + "showing"
    return None


def topology_without(tree, branches):
    paths = {path: identity for path, identity, _ in tree.nodes}
    omitted = [path for path, identity, _ in tree.nodes if identity in branches]
    return tuple((identity, paths.get(path[:-1]), visible) for path, identity, visible in tree.nodes
                 if not any(path[:len(branch)] == branch for branch in omitted))


def same_transition(before, after, branches):
    return (before.selected == after.selected
            and all(identity not in branches for identity in (before.selected, after.selected))
            and topology_without(before, branches) == topology_without(after, branches))


PANEL_WITNESSES = ("permissions", "collection", "caption", "deny", "allow", "inner-button")
PERMISSION_PANEL_ROLES = ("notification", "panel", "section", "grouping", "filler")


def permission_panel_marks(branch):
    return {name: [row for row in branch if has_permission_mark(row, name)]
            for name in ("notification", "button-host", "contradictory", *PANEL_WITNESSES)}


def permission_button_hosts(marks):
    if any(len(marks[name]) != 1 for name in ("deny", "allow")) or len(marks["button-host"]) != 2:
        return None
    hosts = [marks[name][0] for name in ("deny", "allow")]
    if (hosts[0] is hosts[1] or any(host not in marks["button-host"] for host in hosts)
            or any(picker_descendant(left, right) for left, right in (hosts, hosts[::-1]))):
        return None
    return hosts


def menu_is_panel_child(shell, panel):
    return picker_descendant(shell, panel) and shell["path"][:-1] == panel["path"]


def menu_follows_button_hosts(shell, panel, hosts):
    return all(picker_descendant(host, panel) and host["path"] < shell["path"] for host in hosts)


def permission_menu_position_proved(shell, rows, question, tree, pid):
    """Prove only the position of the refused shell in the acquired native tree."""
    if tree is None or not picker_descendant(shell, question):
        return False
    chrome = native(rows)
    branch = [question, *(row for row in chrome if picker_descendant(row, question))]
    question_path = question["path"]
    inventory = {path: identity for path, identity, _ in tree.nodes if path[:len(question_path)] == question_path}
    menus = [row for row in chrome if row["path"] in inventory and permission_menu_candidate(row)]
    if (len(menus) != 1 or menus[0] is not shell or {row["path"] for row in branch} != set(inventory)
            or any(identity[1] != pid for identity in inventory.values())
            or not all(row.get("permission_marks_complete") is True
                       and row.get("permission_attributes") in ("complete-marked", "complete-unmarked")
                       for row in branch)):
        return False
    marks = permission_panel_marks(branch)
    identifiers = marks["notification"]
    if (len(identifiers) > 1 or marks["contradictory"]
            or any(sum(has_permission_mark(row, mark) for mark in ("notification", *PANEL_WITNESSES)) > 1
                   for row in branch)):
        return False
    panel = identifiers[0] if identifiers else question
    hosts = permission_button_hosts(marks)
    return (panel["role"] in PERMISSION_PANEL_ROLES and VISIBLE <= panel["states"]
            and not ({"ACTIVE", "FOCUSED"} & panel["states"]) and not permission_interactive(panel)
            and all(len(marks[name]) <= 1 if identifiers else len(marks[name]) == 1
                    for name in ("permissions", "collection", "caption"))
            and hosts is not None and all(VISIBLE <= host["states"] for host in hosts)
            and menu_is_panel_child(shell, panel) and menu_follows_button_hosts(shell, panel, hosts))


def permission_menu_action_refusal(shell, rows, question, tree, pid):
    prefix = FIREFOX_PERMISSION_MENU_PREFIX + "action"
    fault = shell.get("permission_menu_action_fault")
    if fault is None and shell.get("permission_menu_action") == "delegated":
        fault = "inherited"
    if fault is None:
        return prefix
    position = "placed" if permission_menu_position_proved(shell, rows, question, tree, pid) else "unproved"
    reason = f"{prefix}-{fault}-{position}"
    return reason if reason in FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS else prefix


def permission_panel(rows, question, tree, pid, viewport, *, allow_delegated_menu=False, diagnose_menu_action=False,
                     allow_pending_names=False):
    """Prove the anonymous branch without dropping any native descendants."""
    path = question["path"]
    scope = [row for row in native(rows) if picker_descendant(row, question)]
    branch = [question, *scope]
    inventory = {position: identity for position, identity, _ in tree.nodes if position[:len(path)] == path}
    prefix = FIREFOX_PERMISSION_MENU_PREFIX
    menus = [row for row in branch if permission_menu_candidate(row)]
    require(len(menus) <= 1, prefix + "duplicate")
    shell = menus[0] if menus else None
    menu = None
    if shell is not None:
        require(inventory[shell["path"]][1] == pid, prefix + "ownership")
        failure = shell.get("permission_menu_failure")
        if isinstance(failure, str) and failure in FIREFOX_PERMISSION_MENU_REFUSALS:
            if diagnose_menu_action and failure == prefix + "action":
                failure = permission_menu_action_refusal(shell, rows, question, tree, pid)
            raise CheckFailure(failure)
        interfaces = shell.get("permission_menu_interfaces")
        require(shell.get("permission_menu_attributes") == "exact", prefix + "attributes")
        require(isinstance(interfaces, frozenset), prefix + "interface")
        action = shell.get("permission_menu_action")
        require(action in ("zero", "delegated"), prefix + "action")
        if action == "delegated":
            require(allow_delegated_menu, prefix + "action")
            if diagnose_menu_action and not permission_menu_position_proved(shell, rows, question, tree, pid):
                raise CheckFailure(permission_menu_action_refusal(shell, rows, question, tree, pid))
        shell_path = shell["path"]
        require(not any(position != shell_path and position[:len(shell_path)] == shell_path
                        for position in inventory), prefix + "children")
        menu = PermissionMenu(native_identity(shell), shell["role"], frozenset(shell["states"]), interfaces, action)
    require({row["path"] for row in branch} == set(inventory)
            and all(row.get("permission_marks_complete") is True
                    and row.get("permission_attributes") in ("complete-marked", "complete-unmarked")
                    for row in branch), "attributes")
    require(all(identity[1] == pid for identity in inventory.values()), "ownership")
    require(not question.get("permission_marks") and not caption_values(question)
            and not question["description"].replace("\ufffc", "").strip() and not permission_interactive(question)
            and VISIBLE <= question["states"] and not ({"ACTIVE", "FOCUSED"} & question["states"]), "container")
    marks = permission_panel_marks(branch)
    identifiers = marks["notification"]
    require(len(identifiers) <= 1 and not marks["contradictory"]
            and all(sum(has_permission_mark(row, mark) for mark in ("notification", *PANEL_WITNESSES)) <= 1
                    for row in branch), "identifiers")
    panel = identifiers[0] if identifiers else question
    if shell is not None:
        require(menu_is_panel_child(shell, panel), prefix + "placement")
    if identifiers:
        require(panel is not question and panel["role"] in PERMISSION_PANEL_ROLES
                and VISIBLE <= panel["states"] and not permission_interactive(panel)
                and not ({"ACTIVE", "FOCUSED"} & panel["states"])
                and caption_values(panel) <= {ADDON, PERMISSION_CAPTION}, "container")
        require(all(picker_descendant(row, panel) or row is panel
                    or not (row.get("permission_marks") or caption_values(row) or permission_interactive(row))
                    for row in scope), "containment")
    require(all(row is panel or row["role"] not in ("notification", "dialog", "file chooser", "document web")
                for row in scope), "containment")
    require(all(len(marks[name]) <= 1 if identifiers else len(marks[name]) == 1
                for name in ("permissions", "collection", "caption")), "wording-witnesses")
    delegated = menu is not None and menu.action == "delegated"
    choice_reason = FIREFOX_PERMISSION_CHOICE_PREFIX + "witness" if delegated else "choice-witnesses"
    hosts = permission_button_hosts(marks)
    require(hosts is not None and len(marks["inner-button"]) == 2, choice_reason)
    if shell is not None:
        require(menu_follows_button_hosts(shell, panel, hosts), prefix + "placement")
    choices = []
    for host, label in zip(hosts, PERMISSION_ACTIONS, strict=True):
        inners = [row for row in marks["inner-button"] if picker_descendant(row, host)]
        require(len(inners) == 1 and VISIBLE <= host["states"] and caption_values(host) <= {label}, choice_reason)
        inner = inners[0]
        require(inner["role"] in BUTTONS and VISIBLE <= inner["states"], choice_reason)
        words = caption_values(inner)
        if delegated:
            name = inner.get("permission_choice_name")
            require(inner.get("permission_choice_text") is not None
                    and ENABLED <= inner["states"] and words <= {label}, choice_reason)
            if name != label:
                require(name == "" and allow_pending_names
                        and all(len(marks[mark]) == 1 for mark in ("permissions", "collection", "caption")), choice_reason)
            require(inner.get("permission_choice_action") in ("press", "click"),
                    FIREFOX_PERMISSION_CHOICE_PREFIX + "unrelated-action")
        else:
            require(words == {label}, choice_reason)
        choices.append(inner)
    wording = [row for row in scope if row is not panel
               and (row["role"] in ("heading", "list", "list item")
                    or (row.get("permission_marks") or set()) & {"caption", "permissions", "collection", "list-item"}
                    or caption_values(row).intersection(PERMISSION_LABELS))]
    try:
        panel_extras(scope, choices, hosts, viewport, wording)
    except CheckFailure as failed:
        if delegated and failed.reason.startswith(("extra-control-", "extra-action-")):
            raise CheckFailure(FIREFOX_PERMISSION_CHOICE_PREFIX + "unrelated-action") from None
        raise
    return native_identity(panel), menu, tuple(choices) if delegated else ()


def paired_permission_surface(rows, context, pid, notifications, baseline, prior, viewport, *, detailed,
                              allow_delegated_menu=False, diagnose_menu_action=False):
    """Prove both native roots without pruning rows from the permission classifier."""
    original, trees = baseline
    prefix = "firefox-permission-offer-paired-"
    tree = native_menu_tree(rows, context, pid, prefix + "inventory")
    notifications_in_tree = [path for path, (_, _, role), _ in tree.nodes if role == "notification"]
    require(sorted(row["path"] for row in notifications) == notifications_in_tree, prefix + "inventory")
    notifications = [row for row in notifications if not any(descends(row, parent) for parent in notifications)]
    require(1 <= len(notifications) <= 2, prefix + "count")
    panel = menu = None
    panel_choices = ()
    empty = [row for row in notifications if native_identity(row)[1:] == original.identity[1:]]
    require(len(empty) == 1, prefix + "baseline")
    empty = empty[0]
    try:
        proof = prove_empty_notification(rows, native(rows), empty)
    except CheckFailure:
        raise CheckFailure(prefix + "baseline") from None
    require(empty.get("permission_marks_complete") is True
            and not empty.get("permission_marks") and not permission_interactive(empty)
            and original._replace(identity=proof.identity) == proof, prefix + "baseline")
    entries = {path: identity for path, identity, _ in tree.nodes}
    require(not any(descends(row, empty) for row in rows)
            and not any(path[:len(empty["path"])] == empty["path"] and path != empty["path"]
                        for path in entries), prefix + "baseline")
    question = next((row for row in notifications if row is not empty), None)
    if question is None:
        require(prior is not None and prior.pair is not None, prefix + "count")
        retired = {(identity[1], identity[2]) for identity, *_ in prior.evidence}
        require(not retired.intersection((address, owner) for address, owner, _ in entries.values())
                and not any(native_permission_fragments(native(rows)))
                and not any(row.get("permission_marks") for row in native(rows)), prefix + "departure")
        # A returning popup or menu has its own independent proof. A change in the
        # empty path still needs an exact topology comparison with a prior tree.
        frame_path = context[2][0]
        def lineage(mapping, path):
            return tuple(mapping.get(path[:length]) for length in range(len(frame_path), len(path) + 1))

        clicked = prior.pair.empty.identity[0]
        clicked_entries = {path: identity for path, identity, _ in prior.pair.tree.nodes}
        require(lineage(entries, empty["path"]) == lineage(clicked_entries, clicked)
                and (empty["path"] == original.identity[0]
                     or any(tree == before for before in trees)), prefix + "topology")
    else:
        require(not descends(question, empty) and not descends(empty, question), prefix + "topology")
        marked = (question.get("permission_marks_complete") is True
                  and has_permission_mark(question, "notification"))
        if prior is not None and prior.pair is not None:
            require(native_identity(question) == prior.notification, prefix + "question")
        branch = entries[question["path"]]
        topology = (all(branch[:2] != identity[:2] for before in trees for _, identity, _ in before.nodes)
                    and any(same_transition(before, tree, {branch}) for before in trees))
        outside = any(row is not question and not picker_descendant(row, question)
                      and row.get("permission_marks") for row in native(rows))
        panel_verdict = None
        if not marked and topology and not outside and question.get("permission_attributes") == "complete-unmarked":
            try:
                panel, menu, panel_choices = permission_panel(
                    rows, question, tree, pid, viewport, allow_delegated_menu=allow_delegated_menu,
                    diagnose_menu_action=diagnose_menu_action, allow_pending_names=prior is None)
            except CheckFailure as failed:
                if (failed.reason in FIREFOX_PERMISSION_MENU_REFUSALS
                        or failed.reason in FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS
                        or failed.reason in FIREFOX_PERMISSION_CHOICE_REFUSALS):
                    raise
                panel_verdict = failed.reason
        if (not marked and panel is None) or (topology and outside):
            if prior is not None and prior.pair is not None and prior.pair.panel is not None:
                raise CheckFailure(PERMISSION_PROMPT_UNSETTLED)
            reason = prefix + "question"
            if detailed and prior is None:
                reason = refused_pair_diagnostic(rows, context, pid, viewport, question,
                                                 tree, topology=topology, outside=outside, panel_verdict=panel_verdict)
            raise CheckFailure(reason)
        require(topology, prefix + "topology")
        if prior is not None and prior.pair is not None:
            require(panel == prior.pair.panel, prefix + "question")
            require(menu == prior.pair.menu, FIREFOX_PERMISSION_MENU_PREFIX + "changed")
    return PermissionPair(proof, tree, panel, menu), question, panel_choices


def refused_pair_diagnostic(rows, context, pid, viewport, question, tree, *, topology, outside,
                            panel_verdict=None, wording_blocker=()):
    """Describe a refusal from the captured tree without returning a choice."""
    fallback = "firefox-permission-offer-paired-question"
    try:
        attributes = question.get("permission_attributes")
        candidate = bool(permission_candidates(native(rows), [question], None))
        marked = unmarked = "withheld"
        if topology:
            def presentation(stock):
                verdict, _ = permission_presentation(rows, viewport, pid, None, question, context, None,
                                                     stock=stock, detailed=True, diagnostic_tree=tree)
                return verdict.removeprefix("firefox-permission-offer-")

            if has_permission_mark(question, "notification"):
                marked = presentation(True)
            unmarked = presentation(False)
        reason = ":".join((FIREFOX_PAIRED_DIAGNOSTIC, attributes,
                           "retained" if topology else "changed", "outside" if outside else "inside",
                           "eligible" if candidate else "ineligible", marked, unmarked))
        scope = [row for row in native(rows) if picker_descendant(row, question)]
        if attributes == "complete-unmarked" and any("permission_attributes" in row for row in scope):
            counts = [sum(has_permission_mark(row, mark) for row in scope)
                      for mark in ("notification", *PANEL_WITNESSES)]
            witnesses = "".join(str(min(count, 3)) for count in counts)
            verdict = panel_verdict.removeprefix("firefox-permission-offer-") if panel_verdict else "withheld"
            flat = flat_duplicate_kind(scope) if unmarked == "duplicates" else "none"
            finding = wording_blocker if verdict == "wording-conflict" else ()
            reason += ":" + ":".join((witnesses, *finding, verdict, flat))
        return reason if paired_diagnostic_reason(reason) else fallback
    except Exception:
        return fallback


def flat_duplicate_kind(scope):
    if any(len(named(scope, label, PERMISSION_PROMPT_ROLES)) > 1 for label in PERMISSION_LABELS):
        return "wording"
    for label, mark in zip(PERMISSION_ACTIONS, ("deny", "allow"), strict=True):
        matching = named(scope, label, BUTTONS)
        if len(matching) > 1:
            hosts = [row for row in matching if has_permission_mark(row, mark)]
            if len(hosts) == 1 and len(matching) == 2 and any(
                    has_permission_mark(row, "inner-button") and picker_descendant(row, hosts[0]) for row in matching):
                return "labels"
            return "choices"
    return "actions"


def presented_branch(before, after, paths, pid, reason, *, roles=MENU_BRANCH_ROLES):
    old = {identity: visible for _, identity, visible in before.nodes}
    common = [entry for entry in after.nodes if all(path[:len(entry[0])] == entry[0] for path in paths)]
    candidates = [(path, identity) for path, identity, visible in common
                  if visible and not old.get(identity, False) and identity[2] in roles]
    # The outer newly presented panel contains both the heading and target. A
    # preexisting visible ancestor or the frame itself does not establish a menu.
    require(candidates, reason)
    path, identity = candidates[0]
    require(identity[1] == pid and all(owner == pid for ancestor, (_, owner, _), _ in after.nodes
                                      if any(target[:len(ancestor)] == ancestor for target in paths)), reason)
    return path, identity


def menu_row_proof(row):
    return (native_identity(row), row["ancestors"], row["role"], row["name"], row["text"],
            row["description"], frozenset(row["states"]), row["rect"], row.get("menu_title_tag"))


def primary_extension_action(row):
    return row["role"] in BUTTON_ROLES and (row["name"] == ADDON or row["name"].startswith(ADDON + " "))


def menu_geometry(row, viewport):
    return typed_bounds(row["rect"], positive=True) and in_view(row, viewport)


def visible_menu_structure(row, role, owner, pid):
    return (row is not None and owner == pid and row.get("owner") == pid
            and role in MENU_STRUCTURAL_ROLES and row["role"] == role and not row["name"]
            and VISIBLE <= row["states"]
            and not ({"ACTIVE", "FOCUSED", "FOCUSABLE", "EDITABLE"} & row["states"]))


def extension_site_status(rows, tree, action, viewport, pid, reason, *, returning=False):
    """Retain the selected status, including an independently traversed XUL label."""
    allowed = FRESH_SITE_STATUS | {TEMPORARY_SITE_STATUS} if returning else FRESH_SITE_STATUS
    evidence = []
    name, description = action["name"], action["description"]
    if name != ADDON:
        evidence.append((name[len(ADDON) + 1:], "name"))
    if description and description != ADDON:
        status = description[len(ADDON) + 1:] if description.startswith(ADDON + " ") else description
        evidence.append((status, "description"))
    selected = []
    native_rows = {row["path"]: row for row in rows}
    for row in rows:
        if row["role"] not in MENU_STATUS_ROLES or not picker_descendant(row, action):
            continue
        if not VISIBLE <= row["states"]:
            continue
        values = {text for text in (row["name"], row["text"])
                  if text and text != ADDON and "\ufffc" not in text}
        if not values:
            continue
        require(len(values) == 1 and row.get("owner") == pid and row.get("native_path")
                and menu_geometry(row, viewport) and menu_geometry(row, action["rect"])
                and not ({"EDITABLE", "FOCUSED", "FOCUSABLE"} & row["states"])
                and all(visible and visible_menu_structure(native_rows.get(path), role, owner, pid)
                        for path, (_, owner, role), visible in tree.nodes
                        if len(action["path"]) < len(path) < len(row["path"])
                        and row["path"][:len(path)] == path), reason)
        selected.append((next(iter(values)), menu_row_proof(row)))
    # An unselected deck label cannot stand in for the selected visible one.
    # Multiple separate visible statuses do not prove which is selected.
    require(len(selected) <= 1, reason)
    evidence.extend(selected)
    require(evidence and all(status in allowed for status, _ in evidence)
            and len({status for status, _ in evidence}) == 1, reason)
    return tuple(evidence)


def same_notification_transition(before, after):
    old_context, old = before
    new_context, new = after
    if old_context != new_context or (old is None) != (new is None):
        return False
    if old is None:
        return True
    return old.identity[1:] == new.identity[1:] and old._replace(identity=new.identity) == new


def return_menu_notifications(rows):
    # Sibling insertion changes traversal indices. Retain the same native
    # identities and presentations while the topology accounts for that shift.
    observations = []
    for row in native(rows):
        if row["role"] == "notification" or any(role == "notification" for role, _ in row["ancestors"]):
            identity, *presentation = menu_row_proof(row)
            observations.append((identity[1:], tuple(presentation), row.get("empty_native"),
                                 row.get("empty_interfaces"), row.get("empty_action"),
                                 row.get("empty_layout"), row.get("empty_frame")))
    return tuple(observations)


def same_menu_panel(tree, chrome, branch_path, controls, pid):
    # Firefox's XUL panel contains structural header and body containers. The
    # paths must converge in the one newly presented outer menu; named panels,
    # hidden containers and interactive controls cannot supply ancestry.
    nodes = {row["path"]: row for row in chrome}
    paths = [control["path"] for control in controls]
    for path, (_, owner, role), visible in tree.nodes:
        if len(path) <= len(branch_path) or path[:len(branch_path)] != branch_path:
            continue
        if visible and role in {"menu", "popup menu"}:
            return False
        if not any(target[:len(path)] == path and target != path for target in paths):
            continue
        if not visible or not visible_menu_structure(nodes.get(path), role, owner, pid):
            return False
    return True


def caption_values(row):
    # Ignore object placeholders only when they supply no words at all.
    return {text for text in (row["name"], row["text"]) if text.replace("\ufffc", "").strip()}


def observe_menu_title_tags(nodes):
    # Firefox chrome's localized h1 can be exposed through a generic AT-SPI
    # role. Read only the element tag on paths to an exact native caption.
    # No other attribute or attribute value leaves this probe.
    paths = {path[:depth] for path, (_, row) in nodes.items() if MENU_TITLE in caption_values(row)
             for depth in range(1, len(path) + 1)}
    for path in sorted(paths & nodes.keys()):
        node, row = nodes[path]
        try:
            attributes = node.getAttributes()
        except ACCESS_ERRORS:
            continue
        if isinstance(attributes, dict):
            tags = [attributes.get("tag")]
        elif isinstance(attributes, (list, tuple)):
            tags = [item[4:] for item in attributes if isinstance(item, str) and item.startswith("tag:")]
        else:
            continue
        if len(tags) == 1 and tags[0] in ("h1", "span"):
            row["menu_title_tag"] = tags[0]


def native_menu_heading(row):
    return row["role"] == "heading" or row["role"] in MENU_TITLE_TAG_ROLES and row.get("menu_title_tag") == "h1"


def extension_menu_title(chrome, tree, root, viewport, pid, reason):
    inside = [row for row in chrome if picker_descendant(row, root)]
    headings = [row for row in inside if native_menu_heading(row)]
    visible = [row for row in headings if VISIBLE <= row["states"]]
    require(len(visible) <= 1, reason("title-duplicate"))
    require(not any(not VISIBLE <= row["states"] and MENU_TITLE in caption_values(row) for row in headings),
            reason("title-hidden"))

    # An exact caption outside a proved native heading remains insufficient.
    heading = visible[0] if visible else None
    captions = [row for row in inside if row is not heading and MENU_TITLE in caption_values(row)]
    require(not captions or heading is not None, reason("title-heading-unproved"))
    require(all(picker_descendant(row, heading) for row in captions), reason("title-misplaced"))
    if heading is None:
        return None
    require(heading.get("owner") == pid, reason("owner"))
    require(not MENU_INTERACTIVE_STATES & heading["states"], reason("title-heading-state"))
    require(menu_geometry(heading, viewport), reason("title-misplaced"))
    words = caption_values(heading)
    require(not words or words == {MENU_TITLE}, reason("title-conflict"))

    # The stock panel has an h1 and one localization span. A positively
    # tagged native span may carry the same caption as its terminal text
    # leaf. Keep both identities, rather than treating two rows as two titles.
    content = [row for row in inside if picker_descendant(row, heading)]
    spans = [row for row in content if row.get("menu_title_tag") == "span"]
    require(len(spans) <= 1, reason("title-duplicate"))
    span = spans[0] if spans else None
    leaves = [row for row in content if row is not span and caption_values(row)]
    require(all(row["role"] in MENU_TITLE_LEAF_ROLES for row in leaves), reason("title-leaf-role"))
    require(len(leaves) <= 1, reason("title-duplicate"))

    # A tag changes only the semantic role check. It cannot supply any
    # caption, visibility, geometry, ancestry or noninteraction evidence.
    pieces = [heading]
    if span is not None:
        require(span["role"] in MENU_TITLE_TAG_ROLES and not native_menu_heading(span), reason("title-leaf-role"))
        require(all(picker_descendant(row, span) for row in leaves), reason("title-misplaced"))
        pieces.append(span)
    pieces.extend(leaves)
    for piece in pieces[1:]:
        require(VISIBLE <= piece["states"], reason("title-hidden"))
        require(piece.get("owner") == pid, reason("owner"))
        require(not MENU_INTERACTIVE_STATES & piece["states"], reason("title-leaf-state"))
        text = caption_values(piece)
        require(not text or text == {MENU_TITLE}, reason("title-conflict"))
        parent = span if piece in leaves and span is not None else heading
        require(menu_geometry(piece, viewport) and menu_geometry(piece, parent["rect"]), reason("title-misplaced"))
        for depth in range(len(parent["path"]) + 1, len(piece["path"])):
            path = piece["path"][:depth]
            wrapper = next((row for row in inside if row["path"] == path), None)
            require(wrapper is not None and visible_menu_structure(wrapper, wrapper["role"], wrapper["owner"], pid),
                    reason("title-misplaced"))

    if leaves or span is not None:
        terminal = pieces[-1]["path"]
        require(not any(len(path) > len(terminal) and path[:len(terminal)] == terminal for path, _, _ in tree.nodes),
                reason("title-leaf-children"))
    if not any(caption_values(piece) for piece in pieces):
        return None
    return tuple(menu_row_proof(piece) for piece in pieces)


class NativeMenuAssembly:
    """Retain the one new branch and each observed witness while it assembles."""

    def __init__(self, toolbar_tree, toolbar):
        self.toolbar_tree = toolbar_tree
        self.toolbar = native_identity(toolbar)[1:], toolbar["role"], toolbar["name"], toolbar["rect"]
        self.branch = None
        self.nodes = ()
        self.words = {}
        self.title = None
        self.action = None
        self.pending = "title-missing"

    def observe(self, tree, chrome, pid, reason):
        topology_reason = reason("traversal-changed")
        identity, role, name, bounds = self.toolbar
        toolbar = next((row for row in chrome if native_identity(row)[1:] == identity), None)
        # Native pointer activation may change focus and hover presentation.
        # The click still belongs to the same visible, operable toolbar button.
        require(toolbar is not None and (toolbar["role"], toolbar["name"], toolbar["rect"]) == (role, name, bounds)
                and VISIBLE | ENABLED <= toolbar["states"], reason("reacquired"))
        if tree == self.toolbar_tree:
            require(self.branch is None, topology_reason)
            require(not any(primary_extension_action(row) and VISIBLE <= row["states"] for row in chrome),
                    reason("choice"))
            return None
        old = {identity: visible for _, identity, visible in self.toolbar_tree.nodes}
        if self.branch is None:
            candidates = [(path, identity) for path, identity, visible in tree.nodes
                          if visible and not old.get(identity, False) and identity[2] in MENU_BRANCH_ROLES
                          and same_transition(self.toolbar_tree, tree, {identity})]
            require(len(candidates) == 1, topology_reason)
            branch_path, self.branch = candidates[0]
        else:
            paths = [path for path, identity, visible in tree.nodes if visible and identity == self.branch]
            require(len(paths) == 1 and same_transition(self.toolbar_tree, tree, {self.branch}), topology_reason)
            branch_path = paths[0]
        root = next((row for row in chrome if row["path"] == branch_path), None)
        require(root is not None and all(identity[1] == pid for path, identity, _ in tree.nodes
                                         if branch_path[:len(path)] == path), reason("owner"))
        paths = {path: identity for path, identity, _ in tree.nodes}
        nodes = tuple((identity, paths[path[:-1]], visible) for path, identity, visible in tree.nodes
                      if path[:len(branch_path)] == branch_path)
        require(all(identity[1] == pid for identity, _, _ in nodes), reason("owner"))
        require(not any(visible and identity != self.branch and identity[2] in
                        {"menu", "popup menu", "notification", "dialog", "file chooser", "document web"}
                        for identity, _, visible in nodes), reason("ancestry"))
        previous = {identity: visible for identity, _, visible in self.nodes}
        retained = tuple((identity, parent, previous[identity]) for identity, parent, visible in nodes
                         if identity in previous and (visible or not previous[identity]))
        require(retained == self.nodes, topology_reason)
        self.nodes = nodes

        branch_rows = [row for row in chrome if row is root or picker_descendant(row, root)]
        require({(row["native_path"], row["owner"], row["role"]) for row in branch_rows
                 if VISIBLE <= row["states"]} == {identity for identity, _, visible in nodes if visible}, topology_reason)
        for row in branch_rows:
            identity = native_identity(row)[1:]
            for field in ("name", "text", "description", "menu_title_tag"):
                word = row.get(field, "")
                key = (identity, field)
                if key in self.words:
                    require(self.words[key] == word, reason("reacquired"))
                elif word.replace("\ufffc", "").strip():
                    self.words[key] = word
        return root

    def prove(self, rows, tree, viewport, pid, reason, *, returning=False):
        chrome = native(rows)
        root = self.observe(tree, chrome, pid, reason)
        if root is None:
            return None
        title = extension_menu_title(chrome, tree, root, viewport, pid, reason)
        require(self.title is None or self.title == title, reason("reacquired"))
        self.title = title

        actions = [row for row in chrome if primary_extension_action(row) and VISIBLE <= row["states"]]
        require(len(actions) <= 1, reason("choice"))
        status = None
        if actions:
            action = actions[0]
            require(action.get("owner") == pid, reason("owner"))
            require(ENABLED <= action["states"], reason("disabled"))
            require(menu_geometry(action, viewport), reason("geometry"))
            require(picker_descendant(action, root), reason("ancestry"))
            status = extension_site_status(chrome, tree, action, viewport, pid, reason("status"), returning=returning)
        proof = (menu_row_proof(action), status) if actions else None
        require(self.action is None or self.action == proof, reason("reacquired"))
        self.action = proof
        controls = actions[:]
        if title is not None:
            heading_path = title[0][0][0]
            heading = next(row for row in chrome if row["path"] == heading_path)
            controls.append(heading)
        require(same_menu_panel(tree, chrome, root["path"], controls, pid), reason("ancestry"))
        if title is None or not actions:
            self.pending = "title-missing" if title is None else "choice"
            return None
        require(heading_path < action["path"], reason("title-misplaced"))
        return NativeMenuChoice(tree, self.branch, title, proof[0], status), action


def retained_menu_choice(chrome, tree, menu, viewport, pid, reason, *, returning=False):
    for expected in (*menu.title, menu.action):
        matches = [row for row in chrome if native_identity(row) == expected[0]]
        require(len(matches) == 1 and menu_row_proof(matches[0]) == expected, reason("action"))
    action = matches[0]
    root_path = next(path for path, identity, _ in tree.nodes if identity == menu.branch)
    root = next(row for row in chrome if row["path"] == root_path)
    require(extension_menu_title(chrome, tree, root, viewport, pid, lambda _: reason("action")) == menu.title,
            reason("action"))
    require(extension_site_status(chrome, tree, action, viewport, pid, reason("status"), returning=returning)
            == menu.status, reason("status"))


def menu_controls_departed(tree, menu):
    controls = {proof[0][1:] for proof in (*menu.title, menu.action)}
    controls.update(proof[0][1:] for _, proof in menu.status if isinstance(proof, tuple))
    return not any(visible and identity[:2] in controls for _, identity, visible in tree.nodes)


def prove_menu_popup(tree, chrome, menu, root, viewport, pid, reason):
    require(root.get("owner") == pid and menu_geometry(root, viewport), reason("popup"))
    # The old controls must cease showing by identity. Refuse replacement
    # menu controls too, including a heading whose only caption is a text leaf.
    visible = [row for row in chrome if VISIBLE <= row["states"]]
    headings = [row for row in visible if native_menu_heading(row)]
    require(menu_controls_departed(tree, menu) and not any(
        primary_extension_action(row) or MENU_TITLE in caption_values(row) and
        (native_menu_heading(row) or row["role"] in ("label", "section") or
         row["role"] in MENU_TITLE_LEAF_ROLES and any(picker_descendant(row, heading) for heading in headings))
        for row in visible), reason("action"))
    transition_reason = reason("traversal-changed")
    _, branch = presented_branch(menu.tree, tree, (root["path"],), pid, transition_reason,
                                 roles=MENU_BRANCH_ROLES | {"document web", "internal frame"})
    require(not any(identity == menu.branch and visible and root["path"][:len(path)] != path
                    for path, identity, visible in tree.nodes), transition_reason)
    require(same_transition(menu.tree, tree, {menu.branch, branch}), transition_reason)
    return branch


POPUP_DOCUMENT_EVENTS = (
    "object:children-changed:add",
    "object:state-changed:showing",
    "object:state-changed:visible",
    "document:load-complete",
)
POPUP_EVENT_LIMIT = 128


def popup_event_loop():
    from gi.repository import Atspi, GLib, GObject

    return (GLib.MainContext.default(), GLib.timeout_source_new, Atspi.EventListener.new,
            Atspi.Accessible, GObject.Value)


class PopupPresentation:
    """Keep only the native identity from the original application after activation."""

    def __init__(self, registration, pid):
        self.registration = registration
        self.pid = pid
        self.armed = False
        self.document = None
        self.failure = None
        self.deliveries = 0

    @contextmanager
    def listen(self):
        reason = preopen_reason("popup", "setup")
        listener = None
        attempted = []
        completed = False
        try:
            try:
                (self.context, self.timeout, create_listener,
                 self.accessible_type, self.value_type) = popup_event_loop()
                listener = create_listener(self.observe, None)
                require(listener is not None, reason)
            except Exception:
                raise CheckFailure(reason) from None
            reason = preopen_reason("popup", "registration")
            try:
                # The pyatspi compatibility wrapper discards the admission result.
                for kind in POPUP_DOCUMENT_EVENTS:
                    attempted.append(kind)
                    require(listener.register_with_app(kind, None, self.registration), reason)
            except Exception:
                raise CheckFailure(reason) from None
            yield
            completed = True
        finally:
            self.armed = False
            self.registration = self.context = self.timeout = self.document = None
            self.accessible_type = self.value_type = None
            retired = True
            for kind in attempted:
                try:
                    if not listener.deregister(kind):
                        retired = False
                except Exception:
                    retired = False
            if completed:
                require(retired, preopen_reason("popup", "cleanup"))

    def observe(self, event, _):
        self.deliveries += 1
        if self.deliveries > POPUP_EVENT_LIMIT and self.failure is None:
            self.failure = "callback"
        if not self.armed or self.failure is not None:
            return
        try:
            kind = event.type
            if kind not in POPUP_DOCUMENT_EVENTS:
                return
            if kind in ("object:state-changed:showing", "object:state-changed:visible") and event.detail1 != 1:
                return
            source = event.source
            added = kind == "object:children-changed:add"
            node = event.any_data if added else source
            if added and isinstance(node, self.value_type):
                node = node.get_value()
            if not isinstance(node, self.accessible_type):
                if not added:
                    self.failure = "callback"
                return
            # The application subscription also sees other chrome and documents.
            # Qualify the exact candidate before comparing either endpoint's owner.
            if node.get_role_name() != "document web" or node.get_name() != POPUP:
                return
            if not isinstance(source, self.accessible_type) or source.get_application() != self.registration:
                self.failure = "context"
                return
            if node is not source and node.get_application() != self.registration:
                self.failure = "object-changed"
                return
            address, owner = node.path, node.get_process_id()
            if type(owner) is not int or owner != self.pid:
                self.failure = "object-changed"
            elif (not isinstance(address, str) or not address.startswith("/")
                  or self.document is not None and self.document != (address, owner)):
                self.failure = "popup"
            else:
                self.document = address, owner
        except Exception:
            self.failure = "callback"

    def dispatch(self, block):
        reason = preopen_reason("popup", "pump")
        try:
            dispatched = self.context.iteration(block)
        except Exception:
            raise CheckFailure(reason) from None
        require(type(dispatched) is bool, reason)
        return dispatched

    def check(self, deadline):
        require(self.failure is None, preopen_reason("popup", self.failure or "acquisition"))
        require(time.monotonic() < deadline, preopen_reason("popup", "timeout"))

    def drain_before_click(self, deadline):
        for _ in range(POPUP_EVENT_LIMIT):
            self.check(deadline)
            dispatched = self.dispatch(False)
            self.check(deadline)
            if not dispatched:
                self.deliveries = 0
                return
        raise CheckFailure(preopen_reason("popup", "pump"))

    def wait(self, deadline):
        self.check(deadline)
        setup = preopen_reason("popup", "setup")
        timeout = preopen_reason("popup", "timeout")
        timer = None
        expired = completed = False

        def expire(*_):
            nonlocal expired
            expired = True
            return False

        try:
            try:
                milliseconds = int(max(0, deadline - time.monotonic()) * 1000) + 1
                timer = self.timeout(milliseconds)
                timer.set_callback(expire)
                require(timer.attach(self.context), setup)
            except Exception:
                raise CheckFailure(setup) from None
            for _ in range(POPUP_EVENT_LIMIT):
                self.check(deadline)
                blocking = self.document is None
                dispatched = self.dispatch(blocking)
                self.check(deadline)
                require(not expired, timeout)
                # An empty blocking wake proves nothing. Only a separate
                # nonblocking idle turn after acquisition proves queue drainage.
                if not blocking and not dispatched:
                    completed = True
                    return
            raise CheckFailure(timeout if self.document is None else preopen_reason("popup", "pump"))
        finally:
            if timer is not None:
                try:
                    timer.destroy()
                except Exception:
                    if completed:
                        raise CheckFailure(preopen_reason("popup", "cleanup")) from None


def retained_notification(surface, tree, branches):
    _, notice = surface
    if notice is None:
        return True
    _, address, owner = notice.identity
    return any(identity == (address, owner, "notification") for identity, _, _ in topology_without(tree, branches))

def reviewed_popup_identity(root, content):
    prefix = "firefox-permission-before-"
    require(VISIBLE <= root["states"], prefix + "popup-visibility")
    require(root.get("owner") and root.get("native_path") and root.get("path"), prefix + "popup-identity")
    require(root["rect"] is not None, prefix + "popup-geometry")
    require(all(picker_descendant(row, root) for row in content), prefix + "popup-identity")
    try:
        reviewed = reviewed_listing(content)
    except CheckFailure as failed:
        if failed.reason != "firefox-listing-mismatch":
            raise
        raise CheckFailure(prefix + "popup-source") from None
    require(reviewed, prefix + "popup-reviewed")
    require(not previous_delivery(content), prefix + "popup-history")
    require(len(named(content, "Allow local delivery", BUTTONS)) == 1, prefix + "popup-allow-choice")
    require(not named(content, "Send to Kareero", BUTTONS), prefix + "popup-send-choice")
    fields = {text for row in content for text in (row["name"], row["text"]) if text}
    stamps = [text for text in fields if STAMP.fullmatch(text)]
    require(TITLE in fields, prefix + "popup-title")
    require(len(stamps) == 1, prefix + "popup-timestamp")
    return native_identity(root), root["ancestors"], root["rect"], stamps[0]


def confirmed(rows, viewport):
    results = named(rows, "Delivery result", ("panel", "group", "section"))
    require(len(results) <= 1, "firefox-unconfirmed-send")
    if not results or not in_view(results[0], viewport) or results[0]["description"] != RECEIPT:
        return False
    if named(rows, "Send to Kareero", BUTTONS) or named(rows, "Retry send", BUTTONS) or named(rows, "Previous send", ("heading",)):
        return False
    check = control(rows, "Check review status", BUTTONS, viewport, "firefox-unconfirmed-send", focused=True)
    return "FOCUSED" in results[0]["states"] or check is not None


def quit_contains(child, parent):
    if not (VISIBLE <= child["states"] and typed_bounds(child["rect"], positive=True)
            and typed_bounds(parent["rect"], positive=True)):
        return False
    x, y, width, height = child["rect"]
    left, top, outer_width, outer_height = parent["rect"]
    return left <= x and top <= y and x + width <= left + outer_width and y + height <= top + outer_height


def quit_direct(child, parent):
    return child["path"][:-1] == parent["path"] and picker_descendant(child, parent)


def quit_interactive(row):
    if row["role"] == "password text":
        return True
    if row["role"] in {"dialog", "internal frame", "panel", "section", "grouping", "filler"}:
        # A focusable container can hold the native question without being a choice.
        return bool(row["states"] & (PERMISSION_INTERACTIVE_STATES - {"FOCUSABLE"}))
    return permission_interactive(row)


def quit_prompt(rows, frame, tree, pid, *, stage=QuitChoiceStage.FIRST):
    """Retain the exact native prompt to compare immediately before answering."""
    chrome = native(rows)
    require(not any(row["role"] in {"file chooser", "popup menu", "alert"}
                    and row["states"] & {"ACTIVE", "FOCUSED", "SHOWING"} for row in chrome)
            and not any(native_permission_fragments(chrome))
            and not named(chrome, POPUP, ("document web",)), CLOSE_QUESTION)
    dialogs = [row for row in chrome if row["role"] == "dialog" and
               (VISIBLE <= row["states"] or row["states"] & {"ACTIVE", "FOCUSED"})]
    if not dialogs:
        # A question outside a native dialog is never an answerable prompt.
        require(not any(row["name"] in QUIT_QUESTIONS or row["text"] in QUIT_QUESTIONS for row in chrome),
                CLOSE_QUESTION)
        return None
    outer = [row for row in dialogs if row["name"] == ""]
    require(len(outer) == 1, CLOSE_QUESTION)
    outer = outer[0]
    require(quit_direct(outer, frame) and quit_contains(outer, frame)
            and quit_contains(outer, {"rect": frame.get("client_rect", frame["rect"])}), CLOSE_QUESTION)
    branch = [row for row in chrome if picker_descendant(row, outer)]
    owned = [(path, identity, visible) for path, identity, visible in tree.nodes
             if path[:len(outer["path"])] == outer["path"]]
    require(all(identity[1] == pid for _, identity, _ in owned)
            and all(row.get("owner") == pid for row in (outer, *branch)), CLOSE_QUESTION)
    internals = [row for row in branch if row["role"] == "internal frame"]
    panels = [row for row in branch if row["role"] in ("panel", "dialog") and row["name"] in QUIT_QUESTIONS]
    require(len(internals) == len(panels) == 1, CLOSE_QUESTION)
    internal, panel = internals[0], panels[0]
    require(internal["name"] == "" and quit_direct(internal, outer) and quit_contains(internal, outer)
            and quit_direct(panel, internal) and quit_contains(panel, internal), CLOSE_QUESTION)
    expected = QUIT_QUESTIONS[panel["name"]]
    nested = panel["role"] == "dialog"
    if nested:
        require(dialogs == [outer, panel] and len(expected) == 3 and panel["rect"] == internal["rect"], CLOSE_QUESTION)
    else:
        require(dialogs == [outer], CLOSE_QUESTION)
    questions = [row for row in chrome if row["text"] in QUIT_QUESTIONS]
    require(len(questions) == 1, CLOSE_QUESTION)
    question = questions[0]
    require(question["role"] == "section" and question["text"] == panel["name"] and
            picker_descendant(question, panel) and quit_contains(question, panel), CLOSE_QUESTION)

    def choice(condition, reason):
        require(condition, firefox_quit_choice_refusal(stage, reason))

    controls = [row for row in branch if row["role"] in BUTTONS]
    choice(len(controls) >= len(expected), QuitChoiceReason.MISSING)
    choice(len(controls) <= len(expected), QuitChoiceReason.ADDITIONAL)
    names = tuple(row["name"] for row in controls)
    choice(set(names) == set(expected), QuitChoiceReason.NAMES)
    choice(names == expected, QuitChoiceReason.ORDER)
    for row in controls:
        choice(picker_descendant(row, panel), QuitChoiceReason.ANCESTRY)
        choice(quit_contains(row, panel), QuitChoiceReason.VISIBILITY)
        choice(ENABLED <= row["states"], QuitChoiceReason.ENABLED)
        choice(row["path"] > question["path"], QuitChoiceReason.POSITION)
    warnings = [row for row in branch if row["role"] == "check box"]
    choice(len(warnings) <= 1, QuitChoiceReason.INVENTORY)
    if warnings:
        warning = warnings[0]
        choice(warning["name"] == QUIT_SHORTCUT_WARNING
               and picker_descendant(warning, panel)
               and quit_contains(warning, panel)
               and (ENABLED | {"CHECKED"}) <= warning["states"]
               and not warning["states"] & {"FOCUSED", "EDITABLE", "INDETERMINATE"},
               QuitChoiceReason.INVENTORY)
    interactive_paths = frame.get("shutdown_interactive", frozenset()) | {
        row["path"] for row in branch if quit_interactive(row)
    }
    choice({(path, identity, visible) for path, identity, visible in owned
            if identity[2] in PERMISSION_INTERACTIVE_ROLES or path in interactive_paths}
           == {(row["path"], (*native_identity(row)[1:], row["role"]), True)
               for row in (*controls, *warnings)}, QuitChoiceReason.INVENTORY)
    if nested:
        body_and_message = {row["path"]: row for row in branch if row["role"] == "section"}
        message = body_and_message.get(question["path"][:-1])
        body = body_and_message.get(question["path"][:-2])
        require(message is not None and body is not None and quit_direct(question, message)
                and quit_direct(message, body) and quit_direct(body, panel)
                and quit_contains(question, message) and quit_contains(message, body)
                and quit_contains(body, panel) and all(quit_direct(row, panel) for row in controls), CLOSE_QUESTION)
    focused = [row for row in rows if "FOCUSED" in row["states"]]
    choice(focused == [controls[-1]], QuitChoiceReason.FOCUS)
    choice("FOCUSABLE" in controls[-1]["states"], QuitChoiceReason.FOCUSABLE)
    return (frame.get("client_rect", frame["rect"]),
            tuple((native_identity(row), row["role"], row["name"], row["text"], row["rect"],
                   frozenset(row["states"])) for row in (outer, *branch)))


class FirefoxSession:
    def __init__(self, firefox: Path, xpi: Path):
        self.firefox, self.xpi = firefox, xpi
        self.process = None
        self.generation = None
        self.window = None
        self.descendants = set()
        self.closed = False
        self.close_started = False
        self.handoff_started = False
        self.handoff_complete = False
        self.confirmed_receipt_branch = None
        self.send_started = False
        self.permission_return = None
        self.permission_context = None
        self.permission_request_started = False
        self.preopen_notification = None
        self.preopen_tree = None
        self.quit_tab_binding = None
        self.quit_tab_states = {}
        self.preopen_application_name = None
        self.preopen_popup = None
        self.preopen_toolbar_clicked = False
        self.preopen_addon_clicked = False
        self.preopen_menu_departed = False
        self.return_menu_choice = None
        self.return_menu_departed = False
        self.return_menu_notice = None
        self.empty_notification = None
        self.permission_prior = None
        self.permission_click_started = False
        self.permission_click_completed = False
        self.permission_departing = None
        self.permission_departure = None
        self.observations = []
        self.presentation_title = None
        self.load_binding = None
        self.load_background = None
        self.dismissed_picker = None
        self.waiting_for_picker = False
        self.listed_candidate = None
        self.listed_title = None
        self.first_active_untitled = False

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

    def owned_windows(self, reason="firefox-window-identity"):
        self.owned_generation(reason)
        return [row for row in window_rows(reason) if row[2] == str(self.process.pid)]

    def owned_generation(self, reason):
        try:
            self.identity()
        except CheckFailure:
            raise CheckFailure(reason) from None

    def active(self):
        rows = self.owned_windows()
        mains = [row for row in rows if row[0] == self.window and row[4].endswith("Mozilla Firefox")]
        require(len(mains) == 1, "firefox-window-identity")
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

    def diagnose_permission_menu_action(self):
        return (self.permission_request_started and self.permission_context is not None
                and self.permission_prior is None and not self.permission_click_started and self.permission_return is None
                and self.observations[-1:] == ["firefox-listing-reviewed"])

    def can_read_permission_choices(self):
        if (not self.permission_request_started or self.permission_context is None
                or self.permission_click_started or self.permission_return is not None
                or self.empty_notification is None or self.preopen_tree is None
                or self.preopen_notification is None or self.preopen_notification[0] != self.permission_context):
            return False
        prior = self.permission_prior
        if prior is None:
            return self.observations[-1:] == ["firefox-listing-reviewed"]
        return (self.observations[-1:] == ["firefox-native-grant-observed"]
                and prior.context == self.permission_context)

    def can_read_delegated_permission_menu(self):
        prior = self.permission_prior
        return (self.can_read_permission_choices()
                and (prior is None or prior.pair is not None and prior.pair.panel is not None))

    def snapshot(self, *, requesting=False):
        target = self.active()
        request_read = {"read_permission_request": True} if requesting else {}
        rows = firefox_tree(self.process.pid, read_permission_choices=self.can_read_permission_choices(),
                            read_delegated_menu=self.can_read_delegated_permission_menu(),
                            diagnose_menu_action=self.diagnose_permission_menu_action(),
                            read_shutdown_tabs=self.handoff_started or self.close_started, **request_read)
        require(self.active() == target, "firefox-window-identity")
        return rows

    def permission_snapshot(self, *, requesting=False):
        try:
            return self.snapshot(requesting=True) if requesting else self.snapshot()
        except FirefoxTreeIncomplete:
            return []

    def window_viewport(self, target, reason, *, read=None):
        info = (input_command if read is None else read)("xwininfo", "-id", target, reason=reason)
        patterns = (r"Absolute upper-left X:\s+(-?\d+)", r"Absolute upper-left Y:\s+(-?\d+)",
                    r"Width:\s+(\d+)", r"Height:\s+(\d+)")
        values = [re.search(pattern, info) for pattern in patterns]
        require(all(values), reason)
        viewport = tuple(int(match.group(1)) for match in values)
        require(viewport[2] > 0 and viewport[3] > 0, reason)
        return viewport

    def viewport(self):
        return self.window_viewport(self.active(), "firefox-window-identity")

    def wait(self, predicate, reason, seconds=15, *, interrupt_on_missing=False):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            rows = self.permission_snapshot()
            if rows:
                result = predicate(rows)
                if result:
                    return result
            elif interrupt_on_missing:
                raise FirefoxTreeIncomplete()
            time.sleep(0.12)
        raise CheckFailure(reason)

    def key(self, key, reason):
        target = self.active()
        focus = input_command("xdotool", "getwindowfocus", reason=reason).strip()
        require(focus.isdigit() and int(focus) == int(target, 16), reason)
        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)

    def type(self, value, reason):
        target = self.active()
        focus = input_command("xdotool", "getwindowfocus", reason=reason).strip()
        require(focus.isdigit() and int(focus) == int(target, 16), reason)
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "6", "--", str(value), reason=reason)

    def click(self, row, reason, *, before_input=None):
        require(in_view(row, self.viewport()), reason)
        self.active()
        if before_input is not None:
            before_input()
        self._send_click(row, reason)

    @staticmethod
    def _send_click(row, reason):
        x, y, width, height = row["rect"]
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

        self.wait(load_button, "firefox-addon-load", seconds=35)
        self.activate_load()
        self.load_file()
        self.confirm_loaded_addon()
        self.mark("firefox-paired-addon-loaded")

    def confirm_loaded_addon(self):
        def loaded(rows):
            self.require_dismissed_picker()
            page = within(rows, "document web", DEBUG)
            viewport = self.viewport()
            if not control(page, "Temporary Extensions (1)", BUTTONS, viewport, "firefox-addon-load"):
                return False
            values = visible_values(page, viewport, {"section", "label", "text", "static", "paragraph", "heading",
                                                       "description value", "table cell"})
            return ADDON in values and "listing-inbox@kareero.org" in values

        self.require_dismissed_picker()
        self.wait(loaded, "firefox-addon-load", seconds=20)
        rows, viewport, browser_caption = self.debugger_snapshot()
        context, page = debugger_page(rows, viewport, browser_caption, 1)
        require(self.load_binding == (self.load_principal(), context, browser_caption), "firefox-addon-load")
        values = visible_values(page, viewport, {"section", "label", "text", "static", "paragraph", "heading",
                                                   "description value", "table cell"})
        require(ADDON in values and "listing-inbox@kareero.org" in values, "firefox-addon-load")
        self.require_dismissed_picker()

    def load_principal(self):
        return (self.window, self.process.pid, self.generation, self.firefox)

    def debugger_snapshot(self):
        reason = "firefox-addon-load"
        before = self.owned_windows(reason)
        require(len(before) == 1 and before[0][0] == self.window and before[0][4].endswith("Mozilla Firefox"), reason)
        require(self.x_focus(reason) == (int(self.window, 16), int(self.window, 16)), reason)
        browser_caption = before[0][4]
        rows = firefox_tree(self.process.pid, debugger=True, browser_caption=browser_caption)
        viewport = self.window_viewport(self.window, reason)
        require(self.owned_windows(reason) == before and self.x_focus(reason) == (int(self.window, 16), int(self.window, 16)),
                reason)
        self.owned_generation(reason)
        return rows, viewport, browser_caption

    def activate_load(self):
        reason = "firefox-addon-load"
        require(self.load_binding is None and self.load_background is None, reason)
        rows, viewport, browser_caption = self.debugger_snapshot()
        context, page = debugger_page(rows, viewport, browser_caption, 0)
        require([row.get("owner") for row in rows if row["role"] == "application"] == [self.process.pid], reason)
        button = control(page, "Load Temporary Add-on…", BUTTONS, viewport, reason)
        require(button is not None, reason)
        principal = self.load_principal()

        def pin_background():
            main, owner = int(self.window, 16), str(self.process.pid)
            self.owned_generation(reason)
            clients = window_inventory(reason)
            browser = clients.get(main)
            require(browser is not None and browser[2] == owner and browser[4] == browser_caption
                    and all(xid == main or row[2] != owner for xid, row in clients.items()), reason)
            require(self.x_focus(reason) == (main, main), reason)
            self.owned_generation(reason)
            self.load_background = frozenset((xid, int(row[2])) for xid, row in clients.items() if xid != main)

        self.click(button, reason, before_input=pin_background)
        self.load_binding = (principal, context, browser_caption)

    def current_load_binding(self, rows, browser_caption):
        if self.load_binding is None:
            return False
        principal, expected, caption = self.load_binding
        require(self.load_principal() == principal and browser_caption == caption, PICKER_OWNER)
        require([row.get("owner") for row in rows if row["role"] == "application"] == [self.process.pid], PICKER_REGISTRY)
        context, _, _ = debugger_context(rows, browser_caption, PICKER_ROOTS)
        require(context[:2] == expected[:2], PICKER_REGISTRY)
        require(context[2:] == expected[2:], PICKER_ROOTS)
        return True

    def x_focus(self, reason):
        active = input_command("xdotool", "getactivewindow", reason=reason).strip()
        focused = input_command("xdotool", "getwindowfocus", reason=reason).strip()
        require(active.isdigit() and focused.isdigit(), reason)
        return int(active), int(focused)

    def retain_listed_candidate(self, candidate):
        if not self.waiting_for_picker:
            return
        # A listed but not yet active transient is only a veto on replacement
        # or disappearance. Nothing here establishes its ownership or focus.
        if self.listed_candidate is not None:
            require(candidate is not None and candidate[0] == self.listed_candidate, PICKER_OWNER)
        if candidate is not None:
            self.listed_candidate = candidate[0]
            if candidate[4]:
                require(self.listed_title is None or self.listed_title == candidate[4], CAPTION_CHANGED)
                self.listed_title = candidate[4]

    def picker_owner(self, expected=None, *, allow_pending=False):
        rows = self.owned_windows(PICKER_OWNER)
        candidate = picker_window_row(rows, self.window)
        self.retain_listed_candidate(candidate)
        browser_caption = next(row[4] for row in rows if row[0] == self.window)
        main = int(self.window, 16)
        if candidate is None:
            require(allow_pending and expected is None, PICKER_OWNER)
            crossing = self.x_focus(PICKER_OWNER)
            if crossing == (main, main):
                return None
            # The dialog can be mapped between wmctrl and either X focus
            # query. Identify it independently before crediting that change.
            # This observation never authorizes input or replaces a lost XID.
            candidate = picker_window_row(self.owned_windows(PICKER_OWNER), self.window)
            self.retain_listed_candidate(candidate)
            require(candidate is not None and set(crossing) <= {main, int(candidate[0], 16)}, PICKER_OWNER)
        target = candidate[0]
        require(expected is None or expected == target, PICKER_OWNER)
        xid = int(target, 16)
        before = self.x_focus(PICKER_OWNER)
        if allow_pending and before != (xid, xid):
            require(set(before) <= {main, xid}, PICKER_OWNER)
            return None
        require(before == (xid, xid), PICKER_OWNER)
        props = input_command("xprop", "-id", target, "_NET_WM_PID", "_NET_WM_WINDOW_TYPE", "WM_TRANSIENT_FOR",
                              "_NET_WM_NAME", "WM_NAME", reason=PICKER_OWNER)
        owner = input_command("xdotool", "getwindowpid", target, reason=PICKER_OWNER).strip()
        captions = picker_properties(props, owner, self.process.pid, self.window)
        after_rows = self.owned_windows(PICKER_OWNER)
        after = picker_window_row(after_rows, self.window)
        require(after is not None and after[0] == target and self.x_focus(PICKER_OWNER) == (xid, xid), PICKER_OWNER)
        require(next(row[4] for row in after_rows if row[0] == self.window) == browser_caption, PICKER_OWNER)
        self.owned_generation(PICKER_OWNER)
        require(candidate[4] == after[4], CAPTION_WINDOW_CHANGED)
        self.retain_listed_candidate(after)
        require(not (captions and candidate[4]) or captions[0] == candidate[4], CAPTION_WINDOW_CONFLICT)
        (raw_x_caption if self.load_binding is not None else x_caption)((*captions, candidate[4]))
        return target, (*captions, candidate[4], after[4]), browser_caption

    def wait_for_picker(self):
        self.waiting_for_picker = True
        self.listed_candidate = self.listed_title = None
        self.first_active_untitled = False
        try:
            deadline = time.monotonic() + 12
            while time.monotonic() < deadline:
                owned = self.picker_owner(allow_pending=True)
                if owned:
                    title = self.observe_presentation_title(owned[1])
                    self.first_active_untitled = title is None
                    return owned[0]
                time.sleep(0.1)
            raise CheckFailure("firefox-file-picker-dialog")
        finally:
            self.waiting_for_picker = False

    def observe_presentation_title(self, captions):
        title = (raw_x_caption if self.load_binding is not None else x_caption)(captions)
        require(not (self.load_binding is not None and self.first_active_untitled
                     and title is not None and title not in FILE_TITLES), CAPTION_MISSING)
        if self.load_binding is not None and (title is not None and title not in FILE_TITLES
                or self.presentation_title is not None and self.presentation_title not in FILE_TITLES):
            title = bound_window_caption(captions)
        if title is not None:
            require(self.listed_title is None or self.listed_title == title, CAPTION_CHANGED)
            require(self.presentation_title is None or self.presentation_title == title, CAPTION_CHANGED)
            self.presentation_title = title
        return title

    def partial_picker_conflicts(self, rows, identity, x_title=None):
        if not rows:
            return
        if self.load_binding is not None:
            apps = [row for row in rows if row["role"] == "application"]
            if apps:
                require(len(apps) == 1 and apps[0].get("registration") == self.load_binding[1][0]
                        and apps[0].get("owner") == self.process.pid, PICKER_REGISTRY)
        windows = sorted((row for row in rows if row["role"] in ("dialog", "file chooser")),
                         key=lambda row: row["path"])
        if identity is not None:
            chain, title = identity[:2]
            expected = {entry[1]: entry for entry in chain}
            require(len(windows) <= len(chain), PICKER_SHAPE)
            for row in windows:
                require(row.get("native_path") in expected and row.get("owner") == self.process.pid
                        and picker_chain(row, None)[0] == expected[row["native_path"]], PICKER_SHAPE)
                caption = row.get("caption", row["name"])
                if row["native_path"] == chain[0][1] and caption:
                    require(caption == title if bound_identity(identity) else approved_caption(caption) == title,
                            CAPTION_OUTER_CONFLICT)
                elif caption in FILE_TITLES:
                    require(caption == title, CAPTION_INNER)
            branch = next((row for row in windows if row["native_path"] == chain[0][1]), None)
            if branch:
                require(not any(descends(row, branch) and (row["role"] == "document web"
                            or row.get("owner") not in (None, self.process.pid)) for row in rows), PICKER_SHAPE)
        elif windows:
            outer = windows[0]
            require(len(windows) <= 2 and
                    (len(windows) == 1 or picker_descendant(windows[1], outer)), PICKER_SHAPE)
            require(all(item.get("owner") == self.process.pid for item in windows), PICKER_OWNER)
            caption = outer.get("caption", outer["name"])
            if caption and x_title:
                require(caption == x_title, CAPTION_OUTER_CONFLICT)
            if len(windows) == 2:
                inner = windows[1]
                caption = inner.get("caption", inner["name"])
                if caption and x_title and (inner["role"] == "dialog" or caption in FILE_TITLES):
                    require(caption == x_title, CAPTION_INNER)
            require(not any(descends(row, outer) and (row["role"] == "document web"
                            or row.get("owner") not in (None, self.process.pid)) for row in rows), PICKER_SHAPE)

        inner_path = (identity[0][1][0] if identity is not None and len(identity[0]) == 2
                      else windows[1]["path"] if len(windows) == 2 else None)
        if inner_path is not None:
            require(not any(item["path"] == inner_path and "ACTIVE" in item["states"] for item in windows),
                    PICKER_SHAPE)
            focused = [row for row in rows if "FOCUSED" in row["states"]]
            require_picker_focus(len(focused) <= 1 and all(len(row["path"]) > len(inner_path)
                    and row["path"][:len(inner_path)] == inner_path for row in focused), "partial")
        elif identity is not None and windows:
            outer = windows[0]
            focused = [row for row in rows if "FOCUSED" in row["states"]]
            require_picker_focus(len(focused) <= 1 and all(descends(row, outer) or row is outer for row in focused),
                                 "partial")

    def observe_picker(self, target, identity=None, until=None):
        deadline = time.monotonic() + 15 if until is None else until
        while time.monotonic() < deadline:
            before = self.picker_owner(target)
            before_title = self.observe_presentation_title(before[1])
            viewport = self.window_viewport(target, PICKER_OWNER)
            failure = None
            try:
                rows = firefox_tree(self.process.pid, chooser_only=True, browser_caption=before[2])
            except PickerIncomplete as incomplete:
                failure = incomplete
                partial = getattr(incomplete, "rows", ())
                self.partial_picker_conflicts(partial, identity, before_title or self.presentation_title)
                # The browser is visited first. Chooser-child failures may
                # only settle when that independently pinned branch matched.
                if incomplete.reason == PICKER_INCOMPLETE and self.load_binding is not None:
                    self.current_load_binding(partial, before[2])
            after = self.picker_owner(target)
            require(before[2] == after[2], PICKER_OWNER)
            after_title = self.observe_presentation_title(after[1])
            if failure is not None and before_title is None and after_title is not None:
                self.partial_picker_conflicts(partial, identity, after_title)
            if identity is not None:
                require(all(not title or title == identity[1] for title in (before_title, after_title)), CAPTION_CHANGED)
            if failure is None:
                bound = self.current_load_binding(rows, before[2])
                chooser = accessible_picker(rows, (*before[1], *after[1]), viewport, identity,
                                            bound_titles=(before[1], after[1]) if bound else None)
                if chooser is not None:
                    # Remembered X evidence constrains the fresh complete
                    # observation but never supplies a missing current caption.
                    require(self.presentation_title is None or chooser[4] == self.presentation_title, CAPTION_CHANGED)
                    require(self.listed_title is None or chooser[4] == self.listed_title, CAPTION_CHANGED)
                    require(not (bound_identity(picker_identity(chooser)) and self.first_active_untitled), CAPTION_MISSING)
                    if dialog_browser(chooser[0], chooser[3]):
                        require(before_title is not None and after_title is not None, CAPTION_MISSING)
                require(time.monotonic() < deadline, PICKER_INCOMPLETE)
                return chooser, viewport
            # No partial records can authorize an input. Reobserve under the
            # same transient ownership and keep any previously pinned shape.
            if time.monotonic() >= deadline:
                raise failure
            time.sleep(0.12)
        raise PickerIncomplete(PICKER_INCOMPLETE)

    def wait_for_location(self, target, identity, expected=None, *, location_pin=None, until=None):
        deadline = time.monotonic() + 15 if until is None else until
        reason = PICKER_LOCATION if expected is None else PICKER_READBACK
        while time.monotonic() < deadline:
            chooser, viewport = self.observe_picker(target, identity, until=deadline)
            location = picker_location(chooser, viewport)
            if location is not None and location_pin is not None:
                require(location_identity(location) == location_pin, reason)
            if location is not None and (expected is None or location.get("raw_text") == expected):
                return
            time.sleep(0.12)
        raise CheckFailure(reason)

    def wait_for_dismissal(self, target, identity):
        deadline = time.monotonic() + 15
        main, xid = int(self.window, 16), int(target, 16)
        absent = retired = incomplete_content = False

        def read(*argv, reason=PICKER_DISMISSAL):
            return self.dismissal_command(deadline, target, *argv, reason=reason)

        def inventory():
            nonlocal absent
            browser, candidate = self.dismissal_inventory(target, identity, read)
            require(not absent or candidate is None, PICKER_DISMISSAL)
            absent = candidate is None
            return browser, candidate

        def focus(command):
            value = read("xdotool", command).strip()
            require(re.fullmatch(r"[0-9]{1,10}", value) is not None, PICKER_DISMISSAL)
            current = int(value)
            require(current in (main, xid, 0, 1), PICKER_DISMISSAL)
            return current

        while time.monotonic() < deadline:
            browser, candidate = inventory()
            started_absent = absent
            observed_picker = True
            try:
                # Validate each reply before the next native command can lose
                # the original window. A successful foreign focus is terminal.
                active = focus("getactivewindow")
                focused = focus("getwindowfocus")
                if candidate is not None:
                    captions = self.dismissal_picker_properties(target, candidate[4], identity, retired, read)
                    if (active, focused) == (xid, xid):
                        observed_picker = self.observe_dismissing_picker(target, identity, browser[4], captions, read)
                        incomplete_content = not observed_picker
            except PickerWindowRetired:
                retired = True
            except PickerReadFailed as failed:
                # Only a newly confirmed absence permits another passive
                # sample after a read interruption. Never repeat an unknown
                # failure while the old window remains registered.
                if started_absent:
                    raise
                inventory()
                require(absent, failed.reason)
            else:
                inventory()
                if started_absent and (active, focused) == (main, main):
                    if (focus("getactivewindow"), focus("getwindowfocus")) == (main, main):
                        self.owned_generation(PICKER_DISMISSAL)
                        require(time.monotonic() < deadline, PICKER_DISMISSAL)
                        self.dismissed_picker = target, identity
                        return
                # Zero and PointerRoot carry no keyboard ownership. Neither
                # they nor lost AT-SPI content can stand in for retirement.
                require((active not in (0, 1) and focused not in (0, 1))
                        or absent or retired, PICKER_DISMISSAL)
            if retired and not absent:
                inventory()
            time.sleep(0.1)
        raise CheckFailure("firefox-file-picker-dismissal-incomplete" if incomplete_content else PICKER_DISMISSAL)

    def dismissal_command(self, deadline, target, *argv, reason=PICKER_DISMISSAL):
        remaining = deadline - time.monotonic()
        require(remaining > 0, reason)
        try:
            completed = subprocess.run(argv, capture_output=True, check=True, timeout=min(8, remaining))
        except subprocess.CalledProcessError as failed:
            # A partially successful query can already contain contradictory
            # facts. Losing the window cannot resolve such a response.
            if failed.stdout:
                raise CheckFailure(reason) from None
            if argv[:3] == ("xprop", "-id", target):
                stderr = (failed.stderr or b"").decode(errors="replace")
                errors = re.findall(r"^X Error of failed request:\s*(.+)$", stderr, re.M)
                ids = re.findall(r"^\s*Resource id in failed request:\s*(0x[0-9a-fA-F]+)$", stderr, re.M)
                if errors == ["BadWindow (invalid Window parameter)"] and len(ids) == 1 \
                        and int(ids[0], 16) == int(target, 16):
                    raise PickerWindowRetired() from None
            raise PickerReadFailed(reason) from None
        except subprocess.TimeoutExpired as failed:
            if failed.stdout:
                raise CheckFailure(reason) from None
            raise PickerReadFailed(reason) from None
        except (OSError, subprocess.SubprocessError):
            raise PickerReadFailed(reason) from None
        return completed.stdout.decode(errors="replace")

    def dismissal_inventory(self, target, identity, read=None):
        self.owned_generation(PICKER_DISMISSAL)
        require(self.load_background is not None, PICKER_DISMISSAL)
        by_window = window_inventory(PICKER_DISMISSAL, read=read)
        main, picker = int(self.window, 16), int(target, 16)
        browser = by_window.get(main)
        candidate = by_window.get(picker)
        owner = str(self.process.pid)
        require(browser is not None and browser[2] == owner and browser[4].endswith("Mozilla Firefox")
                and (self.load_binding is None or browser[4] == self.load_binding[2]), PICKER_DISMISSAL)
        background = frozenset((xid, int(row[2])) for xid, row in by_window.items() if xid not in (main, picker))
        require(background == self.load_background, PICKER_DISMISSAL)
        if candidate is not None:
            require(candidate[2] == owner, PICKER_DISMISSAL)
            title = candidate[4]
            if bound_identity(identity):
                require(title, CAPTION_MISSING)
                require(title == identity[1], CAPTION_CHANGED)
            elif title:
                require(approved_caption(title) == identity[1], CAPTION_CHANGED)
        return browser, candidate

    def dismissal_picker_properties(self, target, listed_title, identity, retired, read):
        properties = read("xprop", "-id", target, "_NET_WM_PID", "_NET_WM_WINDOW_TYPE", "WM_TRANSIENT_FOR",
                          "_NET_WM_NAME", "WM_NAME")
        require(not retired, PICKER_DISMISSAL)
        captions = picker_window_properties(properties, self.process.pid, self.window, PICKER_DISMISSAL_OWNER)
        raw = raw_x_caption(captions)
        if bound_identity(identity):
            require(raw is not None, CAPTION_MISSING)
            require(raw == listed_title == identity[1], CAPTION_WINDOW_CONFLICT)
        elif raw is not None:
            require(approved_caption(raw) == identity[1], CAPTION_CHANGED)
        reported = read("xdotool", "getwindowpid", target).strip()
        require(reported == str(self.process.pid), PICKER_DISMISSAL_OWNER)
        return (*captions, listed_title)

    def observe_dismissing_picker(self, target, identity, browser_caption, captions, read):
        viewport = self.window_viewport(target, PICKER_DISMISSAL, read=read)
        try:
            rows = firefox_tree(self.process.pid, chooser_only=True, browser_caption=browser_caption)
        except PickerIncomplete as incomplete:
            rows = getattr(incomplete, "rows", ())
            if incomplete.reason != PICKER_INCOMPLETE:
                raise
            if not rows:
                raise CheckFailure("firefox-file-picker-dismissal-incomplete") from None
            self.partial_picker_conflicts(rows, identity)
            self.current_load_binding(rows, browser_caption)
            return False
        self.current_load_binding(rows, browser_caption)
        if not any(row["role"] in ("dialog", "file chooser") for row in native(rows)):
            return False
        chooser = accessible_picker(rows, captions, viewport, identity,
                                    dismissing_title=identity[1] if bound_identity(identity) else None)
        require_picker(chooser, identity)
        return True

    def require_dismissed_picker(self):
        require(self.dismissed_picker is not None, PICKER_DISMISSAL)
        target, identity = self.dismissed_picker
        _, candidate = self.dismissal_inventory(target, identity)
        require(candidate is None, PICKER_DISMISSAL)

    def load_file(self):
        stage = "presentation"
        self.presentation_title = None
        self.listed_candidate = self.listed_title = None
        self.first_active_untitled = False
        try:
            target = self.wait_for_picker()
            stage = "dialog"
            deadline = time.monotonic() + 15
            identity = None
            while time.monotonic() < deadline:
                chooser, viewport = self.observe_picker(target, identity, until=deadline)
                if chooser:
                    if identity is None:
                        identity = picker_identity(chooser)
                    else:
                        require_picker(chooser, identity)
                    if chooser[2] is not None:
                        break
                time.sleep(0.12)
            else:
                if identity is not None:
                    raise PickerFocusFailure("missing")
                raise CheckFailure(PICKER_ACCESSIBLE)
            if bound_identity(identity):
                bound_initial_focus(chooser, viewport)
            require(time.monotonic() < deadline, PICKER_INCOMPLETE)
            stage = "location"
            input_command("xdotool", "key", "--clearmodifiers", "ctrl+l", reason=PICKER_LOCATION)

            deadline = time.monotonic() + 15
            self.wait_for_location(target, identity, until=deadline)
            chooser, viewport = self.observe_picker(target, identity, until=deadline)
            require_picker(chooser, identity)
            require_picker_focus(chooser[2] is not None, "missing")
            location = picker_location(chooser, viewport)
            require(location is not None, PICKER_LOCATION)
            location_pin = location_identity(location) if bound_identity(identity) else None
            require(location_pin is None or location_pin[1], PICKER_LOCATION)
            require(time.monotonic() < deadline, PICKER_INCOMPLETE)
            input_command("xdotool", "type", "--clearmodifiers", "--delay", "6", "--", str(self.xpi), reason=PICKER_LOCATION)

            stage = "readback"
            deadline = time.monotonic() + 15
            self.wait_for_location(target, identity, str(self.xpi), location_pin=location_pin, until=deadline)
            chooser, viewport = self.observe_picker(target, identity, until=deadline)
            require_picker(chooser, identity)
            require_picker_focus(chooser[2] is not None, "missing")
            location = picker_location(chooser, viewport)
            require(location is not None and location.get("raw_text") == str(self.xpi)
                    and (location_pin is None or location_identity(location) == location_pin), PICKER_READBACK)
            require(time.monotonic() < deadline, PICKER_INCOMPLETE)
            input_command("xdotool", "key", "--clearmodifiers", "Return", reason=PICKER_READBACK)
            stage = "dismissal"
            self.wait_for_dismissal(target, identity)
        except CheckFailure as failed:
            if isinstance(failed, PickerFocusFailure):
                raise CheckFailure(f"{PICKER_FOCUS}-{stage}-{failed.predicate}") from None
            if failed.reason == PICKER_INCOMPLETE:
                phase = "opening" if stage in ("presentation", "dialog") else stage
                raise CheckFailure("firefox-file-picker-" + phase + "-incomplete") from None
            if failed.reason == PICKER_OWNER:
                raise CheckFailure("firefox-file-picker-" + stage + "-owner") from None
            raise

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

        caption_pending = False

        def fixture(rows):
            nonlocal caption_pending
            caption_pending = False
            context, caption, viewport = self.native_permission_window(rows)
            require(context is not None, "firefox-fixture-native-context")
            self.fixture_permission_surface(rows, viewport)
            if not self.fixture_selected(rows):
                return False
            page = within(rows, "document web", TITLE)
            ready = (TITLE in visible_values(page, viewport, {"heading"}) and
                     {EMPLOYER, EXCERPT} <= visible_values(page, viewport, {"paragraph"}))
            caption_pending = ready and context[3] != caption
            return ready and not caption_pending

        try:
            self.wait(fixture, "firefox-fixture")
        except CheckFailure as failed:
            if failed.reason == "firefox-fixture" and caption_pending:
                raise CheckFailure("firefox-fixture-native-caption") from None
            raise
        self.mark("firefox-fixture-opened")

    def fixture_permission_surface(self, rows, viewport):
        reason = "firefox-fixture-native-permission"
        try:
            require(popup(rows)[0] is None, reason)
            state, _ = permission_offer(rows, viewport, self.process.pid)
            if state == "absent":
                return
            # A single anonymous childless surface still needs its direct
            # interface and action proof in the two preopen observations. No
            # question or competing content may be carried into that baseline.
            require(state == "firefox-permission-offer-wording-missing", reason)
            notifications = [row for row in native(rows) if row["role"] == "notification"]
            require(len(notifications) == 1 and not any(picker_descendant(row, notifications[0]) for row in rows), reason)
            require(not any(native_permission_fragments(native(rows))), reason)
        except CheckFailure:
            raise CheckFailure(reason) from None

    def fixture_selected(self, rows):
        tabs = [row for row in native(rows) if row["role"] == "page tab" and "SELECTED" in row["states"]
                and VISIBLE <= row["states"]]
        return len(tabs) == 1 and tabs[0]["name"] == TITLE

    def open_popup(self, *, permission_deadline=None):
        if permission_deadline is None:
            return self.open_initial_popup()
        interrupted = object()

        def wait_action(predicate, phase):
            remaining = permission_deadline - time.monotonic()
            require(remaining > 0, PERMISSION_POPUP_ABSENT)
            result = self.wait(predicate, return_menu_reason(phase), seconds=remaining, interrupt_on_missing=True)
            require(time.monotonic() < permission_deadline, PERMISSION_POPUP_ABSENT)
            return result

        def return_tree(rows):
            require(self.fixture_selected(rows), return_menu_reason("context"))
            self.permission_clear(rows)
            require(popup(rows)[0] is None, PERMISSION_CONFLICT)
            context = permission_context(rows, self.process.pid)
            require(self.preopen_addon_clicked and self.preopen_popup is not None
                    and self.preopen_tree is not None and self.permission_request_started
                    and self.permission_click_completed and context is not None
                    and context == self.permission_context == self.preopen_notification[0],
                    return_menu_reason("context"))
            tree = native_menu_tree(rows, context, self.process.pid, return_menu_reason("traversal-changed"))
            require(tree.selected == self.preopen_tree.selected, return_menu_reason("context"))
            return tree

        def toolbar(rows):
            require(self.fixture_selected(rows), "firefox-toolbar")
            if (self.observe_permission(rows)[0] not in ("absent", PERMISSION_PROMPT_STALE)
                    or popup(rows)[0] is not None):
                return interrupted
            tree = return_tree(rows)
            bar = within(native(rows), "tool bar", "Navigation")
            target = control(bar, "Extensions", BUTTON_ROLES, self.viewport(), "firefox-toolbar")
            if target is not None:
                require(target.get("owner") == self.process.pid, return_menu_reason("owner"))
                return target, tree, return_menu_notifications(rows)
            return None

        target = wait_action(toolbar, "action")
        if target is interrupted:
            # No input has been issued. Observe the reappearance in the grant loop.
            return False
        toolbar_action, toolbar_tree, notice = target
        assembly = NativeMenuAssembly(toolbar_tree, toolbar_action)
        self.preopen_focus(return_menu_reason("context"))
        require(time.monotonic() < permission_deadline, PERMISSION_POPUP_ABSENT)
        self.click(toolbar_action, "firefox-toolbar")

        def menu(rows):
            tree = return_tree(rows)
            require(return_menu_notifications(rows) == notice, return_menu_reason("notification-changed"))
            return assembly.prove(rows, tree, self.viewport(), self.process.pid, return_menu_reason, returning=True)

        choice, _ = self.wait_menu(menu, assembly, return_menu_reason, permission_deadline)
        current = self.permission_snapshot()
        require(current, return_menu_reason("acquisition"))
        reopened = menu(current)
        require(reopened is not None and reopened[0] == choice, return_menu_reason("reacquired"))
        self.preopen_focus(return_menu_reason("context"))
        require(time.monotonic() < permission_deadline, PERMISSION_POPUP_ABSENT)
        self.return_menu_choice = choice
        self.return_menu_notice = notice
        self.click(reopened[1], "firefox-toolbar")
        # The grant loop owns the remaining deadline and the new popup's admission.
        return True

    def observe_return_menu(self, rows, root):
        menu = self.return_menu_choice
        if menu is None:
            return
        context = permission_context(rows, self.process.pid)
        reason = return_menu_reason("traversal-changed")
        require(context is not None and context == self.permission_context, return_menu_reason("context"))
        tree = native_menu_tree(rows, context, self.process.pid, reason)
        require(tree.selected == menu.tree.selected, return_menu_reason("context"))
        require(return_menu_notifications(rows) == self.return_menu_notice,
                return_menu_reason("notification-changed"))
        chrome = native(rows)
        if root is None and tree == menu.tree:
            require(not self.return_menu_departed, reason)
            retained_menu_choice(chrome, tree, menu, self.viewport(), self.process.pid,
                                 return_menu_reason, returning=True)
        else:
            require(menu_controls_departed(tree, menu), return_menu_reason("action"))
            if root is None:
                require(same_transition(menu.tree, tree, {menu.branch})
                        and not any(identity == menu.branch and visible for _, identity, visible in tree.nodes),
                        reason)
                self.return_menu_departed = True
            else:
                prove_menu_popup(tree, chrome, menu, root, self.viewport(), self.process.pid, return_menu_reason)
        self.preopen_focus(return_menu_reason("context"))
        if root is not None:
            self.return_menu_choice = None
            self.return_menu_notice = None

    def observe_permission(self, raw=None):
        rows = self.permission_snapshot() if raw is None else raw
        current = self.current_permission(rows)
        prior = self.permission_prior
        if current[0] == "paired-departed":
            self.permission_departing = None
            reason = "firefox-permission-offer-paired-departure"
            if not self.permission_click_started or not self.permission_click_completed:
                return reason, None
            self.preopen_focus(reason)
            refreshed = self.permission_snapshot()
            second = self.current_permission(refreshed)
            self.preopen_focus(reason)
            if second == current:
                self.remember_permission_departure(rows, refreshed)
                return "absent", None
            return (second[0], None) if second[0] in FIREFOX_PAIRED_OFFER_DISPUTES else (reason, None)
        if current[0] == "absent":
            self.remember_permission_departure(rows)
        else:
            self.permission_departing = None
        if (current[0] != PERMISSION_PROMPT_UNSETTLED or not self.permission_request_started
                or not self.permission_click_started or not self.permission_click_completed
                or self.empty_notification is None or prior is None or self.permission_context != prior.context):
            return current
        # Only the very container seen before the request, then presenting the
        # complete clicked offer, can be compared after its choices disappear.
        # This establishes absence of a chooser, never the extension's answer.
        original, _ = self.empty_notification
        if original[0] != prior.notification:
            return current
        try:
            if empty_chrome_surface(rows) != original:
                return current
        except CheckFailure:
            return current
        refreshed = self.permission_snapshot()
        second = self.current_permission(refreshed)
        if second[0] in (PERMISSION_OFFER_CHANGED, PERMISSION_OFFER_AMBIGUOUS):
            return second
        if second[0] != PERMISSION_PROMPT_UNSETTLED or refreshed != rows:
            return current
        if empty_chrome_surface(refreshed) != original:
            return current
        self.remember_permission_departure(rows, refreshed)
        return "absent", None

    def completed_permission_blank(self):
        return self.preopen_notification[1] if self.preopen_notification is not None else None

    def original_permission_blank(self, rows, tree, notice, reason):
        original = self.completed_permission_blank()
        require(original is not None and notice.get("permission_marks_complete") is True
                and not notice.get("permission_marks") and not permission_interactive(notice), reason)
        current = prove_empty_notification(rows, native(rows), notice)
        require(original.identity[1:] == current.identity[1:] and original._replace(identity=current.identity) == current
                and not any(len(path) > len(notice["path"]) and path[:len(notice["path"])] == notice["path"]
                            for path, _, _ in tree.nodes), reason)
        return current

    def remember_permission_departure(self, rows, refreshed=None):
        prior = self.permission_prior
        if prior is None or not self.permission_click_started or not self.permission_click_completed:
            return

        def proof(current):
            context = permission_context(current, self.process.pid)
            require(context is not None and context == prior.context, PERMISSION_EVIDENCE)
            tree = native_menu_tree(current, context, self.process.pid, PERMISSION_EVIDENCE)
            notices = close_notification_inventory(current, tree, PERMISSION_EVIDENCE)
            require(len(notices) <= 1 and not any(native_permission_fragments(native(current)))
                    and not any(row.get("permission_marks") for row in native(current))
                    and not disputed_permission_window(native(current), context), PERMISSION_EVIDENCE)
            empty = self.original_permission_blank(current, tree, notices[0], PERMISSION_EVIDENCE) if notices else None
            require_no_retired_permission_branch(tree, prior, empty, PERMISSION_EVIDENCE)
            return prior, tree, empty

        try:
            first = proof(rows)
            second = proof(refreshed) if refreshed is not None else self.permission_departing
        except CheckFailure:
            self.permission_departing = None
            return
        if first == second:
            self.permission_departure = first, second
        self.permission_departing = first

    def native_permission_window(self, rows):
        target = self.active()
        original = self.owned_windows()
        require(len(original) == 1 and original[0][0] == target, "firefox-window-identity")
        viewport = self.viewport()
        require(self.active() == target and self.owned_windows() == original, "firefox-window-identity")
        return permission_context(rows, self.process.pid), original[0][4], viewport

    def current_permission(self, rows):
        if not rows:
            return PERMISSION_EVIDENCE, None
        require(self.fixture_selected(rows), "firefox-fixture")
        context, caption, viewport = self.native_permission_window(rows)
        if context is not None and context[3] != caption:
            return PERMISSION_OFFER_CHANGED, None
        if self.permission_context is not None and context != self.permission_context:
            return PERMISSION_OFFER_CHANGED, None
        baseline = None
        if (self.permission_request_started and self.empty_notification is not None
                and self.preopen_notification is not None and self.preopen_tree is not None
                and self.preopen_notification[0] == context):
            original = self.empty_notification[0]
            if same_notification_transition(self.preopen_notification, (context, original)):
                trees = (self.preopen_tree,)
                if self.preopen_popup is not None:
                    trees += (self.preopen_popup[1],)
                baseline = original, trees
        current = permission_offer(rows, viewport, self.process.pid, self.permission_prior, baseline=baseline,
                                   detailed=self.permission_context is not None and self.permission_prior is None,
                                   allow_delegated_menu=self.can_read_delegated_permission_menu(),
                                   diagnose_menu_action=self.diagnose_permission_menu_action())
        if self.permission_click_started and current[0] in FIREFOX_PERMISSION_MENU_REFUSALS:
            return PERMISSION_PROMPT_UNSETTLED, None
        return current

    def preopen_native_surface(self, rows, phase, *, popup_present=False):
        require(not self.permission_request_started and self.permission_prior is None and self.permission_context is None,
                preopen_reason(phase, "baseline"))
        require(rows, preopen_reason(phase, "acquisition"))
        try:
            require((popup(rows)[0] is not None) == popup_present, preopen_reason(phase, "popup"))
        except CheckFailure:
            raise CheckFailure(preopen_reason(phase, "popup")) from None
        require(self.fixture_selected(rows), preopen_reason(phase, "context"))
        state, _ = self.current_permission(rows)
        context = permission_context(rows, self.process.pid)
        require(context is not None, preopen_reason(phase, "context"))
        require(state != PERMISSION_OFFER_CHANGED, preopen_reason(phase, "caption-changed"))
        try:
            proof = before_native_permission(rows, state)
        except CheckFailure as failed:
            chrome = native(rows)
            if failed.reason == "firefox-permission-before-empty-action":
                detail = "action"
            elif any(native_permission_fragments(chrome)):
                detail = "permission-fragments"
            elif disputed_permission_window(chrome, context):
                detail = "context"
            else:
                detail = (FIREFOX_PREOPEN_NATIVE_DETAILS.get(failed.reason, "surface")
                          if isinstance(failed.reason, str) else "surface")
                if phase == "popup" and type(failed.reason) is _EmptyGeometryContext:
                    popup_detail = "empty-geometry-context-" + failed.reason.cause
                    if popup_detail in FIREFOX_POPUP_GEOMETRY_DETAILS:
                        detail = popup_detail
            raise CheckFailure(preopen_reason(phase, detail)) from None
        return context, proof

    def capture_empty_notification_baseline(self):
        """Observe the original native surface twice before opening the extension."""
        require(not self.permission_request_started and self.preopen_notification is None, preopen_reason("first", "baseline"))
        first_rows = self.permission_snapshot()
        first = self.preopen_native_surface(first_rows, "first")
        first_name = self.preopen_name(first_rows, first[0], "first")
        second_rows = self.permission_snapshot()
        second = self.preopen_native_surface(second_rows, "second")
        if first != second:
            raise CheckFailure(preopen_reason("second", preopen_difference(first, second)))
        second_name = self.preopen_name(second_rows, second[0], "second")
        require(first_name == second_name, preopen_reason("second", "application-name"))
        # The complete native traversal is independently acquired along with
        # both empty observations. Only a proven tree can authorize toolbar input.
        first_tree = self.preopen_traversal(first_rows, first, "first")
        second_tree = self.preopen_traversal(second_rows, second, "second")
        require(first_tree == second_tree, preopen_reason("second", "traversal-changed"))
        self.preopen_tree = second_tree
        self.preopen_notification = second
        self.preopen_application_name = second_name

    def preopen_name(self, rows, context, phase):
        app = next(row for row in native(rows) if native_identity(row) == context[1])
        name = bounded_application_name(app.get("raw_application_name"))
        require(name is not None, preopen_reason(phase, "application-name"))
        return name

    def require_preopen_baseline(self, rows, phase):
        current = self.preopen_native_surface(rows, phase)
        if self.preopen_notification != current:
            raise CheckFailure(preopen_reason(phase, preopen_difference(self.preopen_notification, current)))

    def preopen_traversal(self, rows, surface, phase):
        # A plain native observation can still diagnose an empty notification;
        # the toolbar decision below separately requires the complete traversal.
        if not any("native_tree" in row for row in rows if row["role"] == "frame"):
            return None
        return native_menu_tree(rows, surface[0], self.process.pid, preopen_reason(phase, "traversal-changed")
                                if phase != "first" else preopen_reason(phase, "context"))

    def prove_menu(self, rows, assembly):
        phase = "menu"
        surface = self.preopen_native_surface(rows, phase)
        reason = preopen_reason(phase, "traversal-changed")
        require(same_notification_transition(self.preopen_notification, surface),
                preopen_reason(phase, preopen_difference(self.preopen_notification, surface)))
        tree = native_menu_tree(rows, surface[0], self.process.pid, reason)
        choice = assembly.prove(rows, tree, self.viewport(), self.process.pid,
                                lambda detail: preopen_reason(phase, detail))
        if assembly.branch is not None:
            require(retained_notification(surface, tree, {assembly.branch}), reason)
        return choice

    def prove_opened_popup(self, rows, menu):
        phase = "popup"
        root, _ = popup(rows)
        surface = self.preopen_native_surface(rows, phase, popup_present=root is not None)
        reason = preopen_reason(phase, "traversal-changed")
        require(same_notification_transition(self.preopen_notification, surface),
                preopen_reason(phase, preopen_difference(self.preopen_notification, surface)))
        tree = native_menu_tree(rows, surface[0], self.process.pid, reason)
        chrome = native(rows)
        action_reason = preopen_reason(phase, "action")
        controls_departed = menu_controls_departed(tree, menu)
        if root is None:
            # Every intervening observation must preserve the original browser
            # and notification. Only the exact menu or its proven departure is
            # an admissible wait. A later restoration cannot clear a refusal.
            if tree == menu.tree:
                require(not self.preopen_menu_departed, reason)
                retained_menu_choice(chrome, tree, menu, self.viewport(), self.process.pid,
                                     lambda detail: preopen_reason(phase, detail))
            else:
                require(same_transition(menu.tree, tree, {menu.branch})
                        and retained_notification(surface, tree, {menu.branch}), reason)
                require(not any(identity == menu.branch and visible for _, identity, visible in tree.nodes)
                        and controls_departed, action_reason)
                self.preopen_menu_departed = True
            self.preopen_focus(preopen_reason(phase, "context"))
            return None
        branch = prove_menu_popup(tree, chrome, menu, root, self.viewport(), self.process.pid,
                                  lambda detail: preopen_reason(phase, detail))
        require(retained_notification(surface, tree, {menu.branch, branch}), reason)
        self.preopen_focus(preopen_reason(phase, "context"))
        return surface, tree, native_identity(root)

    def preopen_focus(self, reason):
        target = self.active()
        require(self.x_focus(reason) == (int(target, 16), int(target, 16)), reason)

    def wait_menu(self, observe, assembly, reason, deadline):
        while time.monotonic() < deadline:
            rows = self.permission_snapshot()
            require(rows, reason("acquisition"))
            choice = observe(rows)
            self.preopen_focus(reason("context"))
            if choice is not None:
                require(time.monotonic() < deadline, reason(assembly.pending))
                return choice
            time.sleep(0.12)
        raise CheckFailure(reason(assembly.pending))

    def open_initial_popup(self):
        require(not self.preopen_toolbar_clicked and not self.preopen_addon_clicked,
                preopen_reason("toolbar", "action"))

        def toolbar(rows):
            self.require_preopen_baseline(rows, "toolbar")
            reason = preopen_reason("toolbar", "traversal-changed")
            tree = native_menu_tree(rows, self.preopen_notification[0], self.process.pid, reason)
            require(self.preopen_tree is not None and tree == self.preopen_tree, reason)
            bar = within(native(rows), "tool bar", "Navigation")
            target = control(bar, "Extensions", BUTTON_ROLES, self.viewport(), "firefox-toolbar")
            if target is not None:
                require(target.get("owner") == self.process.pid, preopen_reason("toolbar", "action"))
                return target, tree
            return None

        try:
            target, toolbar_tree = self.wait(toolbar, "firefox-toolbar", interrupt_on_missing=True)
        except FirefoxTreeIncomplete:
            raise CheckFailure(preopen_reason("toolbar", "acquisition")) from None
        self.preopen_focus(preopen_reason("toolbar", "context"))
        self.preopen_toolbar_clicked = True
        self.click(target, "firefox-toolbar")
        deadline = time.monotonic() + 15
        assembly = NativeMenuAssembly(toolbar_tree, target)

        def reason(detail):
            return preopen_reason("menu", detail)

        def menu(rows):
            return self.prove_menu(rows, assembly)

        choice, _ = self.wait_menu(menu, assembly, reason, deadline)
        presentation = PopupPresentation(self.preopen_notification[0][0], self.process.pid)
        with presentation.listen():
            current = self.permission_snapshot()
            require(current, reason("acquisition"))
            reopened = menu(current)
            require(reopened is not None and reopened[0] == choice, reason("reacquired"))
            self.preopen_focus(reason("context"))
            popup_deadline = None

            def arm():
                nonlocal popup_deadline
                # A preloaded document may finish while checking focus, the
                # viewport or the current window. All those events are stale.
                presentation.drain_before_click(deadline)
                now = time.monotonic()
                require(now < deadline and not self.preopen_addon_clicked, reason("reacquired"))
                popup_deadline = now + 15
                self.preopen_addon_clicked = presentation.armed = True

            self.click(reopened[1], "firefox-toolbar", before_input=arm)
            require(popup_deadline is not None, preopen_reason("popup", "acquisition"))
            presentation.wait(popup_deadline)
            rows = self.permission_snapshot()
            require(rows, preopen_reason("popup", "acquisition"))
            proved = self.prove_opened_popup(rows, choice)
            presentation.check(popup_deadline)
            require(proved is not None and proved[2][1:] == presentation.document, preopen_reason("popup", "popup"))
        require(time.monotonic() < popup_deadline, preopen_reason("popup", "timeout"))
        self.preopen_popup = proved
        return True

    def original_no_permission_offer(self, raw, *, requesting=False):
        context_reason = "firefox-permission-pre-request-context" if requesting else PERMISSION_OFFER_CHANGED
        popup_reason = "firefox-permission-pre-request-popup" if requesting else PERMISSION_OFFER_CHANGED
        notice_reason = "firefox-permission-pre-request-notification" if requesting else PERMISSION_OFFER_CHANGED
        require(not self.permission_request_started, PERMISSION_OFFER_CHANGED)
        state, _ = self.observe_permission(raw)
        require(not requesting or state != PERMISSION_OFFER_CHANGED, context_reason)
        first = before_permission(raw, state)
        if self.empty_notification is not None:
            require(first == self.empty_notification, notice_reason)
        context = permission_context(raw, self.process.pid)
        baseline = self.preopen_notification
        tree = None
        if self.preopen_popup is not None:
            baseline, tree, popup_identity = self.preopen_popup
            root, _ = popup(raw)
            require(context is not None and context == baseline[0], context_reason)
            require(root is not None and native_identity(root) == popup_identity
                    and native_menu_tree(raw, context, self.process.pid, popup_reason) == tree, popup_reason)
            require((context, first[0] if first is not None else None) == baseline, notice_reason)
        def requires_preopen(proof):
            return proof is not None and (proof.action == "ancestor" or proof.layout == "no-layout")

        if (requires_preopen(baseline[1] if baseline is not None else None)
                or requires_preopen(first[0] if first is not None else None)):
            require(first is not None and baseline == (permission_context(raw, self.process.pid), first[0]),
                    "firefox-permission-before-empty-baseline")
        return context, first, tree

    def require_no_permission_offer(self, raw):
        _, first, tree = self.original_no_permission_offer(raw)
        if first is None:
            return
        # The second acquisition refreshes every native node and rechecks the
        # original active process, application registration, frame and fixture.
        current = self.permission_snapshot()
        require(current, PERMISSION_EVIDENCE)
        present, _ = self.observe_permission(current)
        second = before_permission(current, present)
        require(first == second and permission_context(raw, self.process.pid) ==
                permission_context(current, self.process.pid), PERMISSION_OFFER_CHANGED)
        if self.preopen_popup is not None:
            require(native_menu_tree(current, permission_context(current, self.process.pid),
                                     self.process.pid, PERMISSION_OFFER_CHANGED) == tree, PERMISSION_OFFER_CHANGED)
        def targets(surface):
            return [(row["path"], row["role"], row["name"], frozenset(row["states"]), row["rect"])
                    for row in surface if "FOCUSED" in row["states"] or row["name"] == "Allow local delivery"]

        require(targets(raw) == targets(current), PERMISSION_OFFER_CHANGED)
        self.empty_notification = second

    def permission_clear(self, raw):
        state, _ = self.observe_permission(raw)
        if state in ("absent", PERMISSION_PROMPT_STALE):
            return True
        if state == "live":
            raise CheckFailure(PERMISSION_PROMPT_PRESENT)
        raise CheckFailure(state)

    def wait_permission_offer(self, deadline):
        waiting_names = initial = None
        consecutive = False
        reason = "firefox-permission-prompt"
        while time.monotonic() < deadline:
            state, offer = self.observe_permission()
            if state == PERMISSION_NAMES_PENDING or state == "live" and offer.choices:
                self.preopen_focus(FIREFOX_PERMISSION_CHOICE_PREFIX + "focus")
            if state == PERMISSION_NAMES_PENDING:
                if initial is not None:
                    raise _PermissionOfferInterruption(FirefoxPermissionInterruption.PENDING_AFTER_COMPLETE)
                if waiting_names is not None and not advances_permission_names(waiting_names, offer):
                    raise _PermissionOfferInterruption(FirefoxPermissionInterruption.PENDING_CONFLICT)
                waiting_names = offer
                reason = FIREFOX_PERMISSION_CHOICE_TIMEOUT
            elif state == "live":
                if initial is None:
                    if waiting_names is not None and not advances_permission_names(waiting_names, offer):
                        raise _PermissionOfferInterruption(FirefoxPermissionInterruption.FIRST_COMPLETION_CONFLICT)
                    initial = offer
                else:
                    if offer != initial:
                        raise _PermissionOfferInterruption(complete_offer_mismatch(initial, offer))
                    if consecutive:
                        return offer
                reason = "firefox-permission-offer-unconfirmed"
                consecutive = True
            else:
                if state == PERMISSION_OFFER_CHANGED:
                    raise _PermissionOfferInterruption(FirefoxPermissionInterruption.CLASSIFIED_CHANGED)
                require(state not in FIREFOX_OFFER_DISPUTES and state not in FIREFOX_PAIRED_OFFER_DISPUTES
                        and state not in FIREFOX_PERMISSION_MENU_REFUSALS
                        and state not in FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS
                        and state not in FIREFOX_PERMISSION_CHOICE_REFUSALS
                        and not paired_diagnostic_reason(state) and state != PERMISSION_OFFER_AMBIGUOUS, state)
                # Pending names or the proved paired menu prevent restarting the observation.
                if waiting_names is not None or (
                        initial is not None and initial.pair is not None and initial.pair.menu is not None):
                    if state == "absent":
                        raise _PermissionOfferInterruption(FirefoxPermissionInterruption.DISAPPEARED)
                    raise CheckFailure(state)
                consecutive = False
                reason = state if state != "absent" else "firefox-permission-prompt"
            time.sleep(0.12)
        raise CheckFailure(reason)

    def click_permission_offer(self, offer, deadline):
        reason = PERMISSION_OFFER_CHANGED
        require(not self.permission_click_started and time.monotonic() < deadline, reason)
        def reprove():
            current = self.observe_permission()
            detail = current[0]
            if (detail in FIREFOX_PERMISSION_MENU_REFUSALS or detail in FIREFOX_PERMISSION_CHOICE_REFUSALS
                    or offer.pair is not None and detail in FIREFOX_PAIRED_OFFER_DISPUTES):
                raise CheckFailure(detail)
            require(current == ("live", offer), reason)

        reprove()
        target = self.active()
        require(self.x_focus(reason) == (int(target, 16), int(target, 16)), reason)
        x, y, width, height = offer.target["rect"]
        center = (x + width // 2, y + height // 2)
        input_command("xdotool", "mousemove", str(center[0]), str(center[1]), reason=reason)
        require(time.monotonic() < deadline, reason)
        reprove()
        pointer = input_command("xdotool", "getmouselocation", "--shell", reason=reason)
        coordinates = [re.findall(rf"^{axis}=(-?\d+)$", pointer, re.M) for axis in ("X", "Y")]
        require(all(len(values) == 1 for values in coordinates)
                and tuple(int(values[0]) for values in coordinates) == center, reason)
        require(self.active() == target and self.x_focus(reason) == (int(target, 16), int(target, 16))
                and time.monotonic() < deadline, reason)
        self.permission_click_started = True
        input_command("xdotool", "click", "1", reason="firefox-permission-prompt")
        self.permission_click_completed = True

    def permission_request_view(self, raw, stamp):
        context_reason = "firefox-permission-pre-request-context"
        popup_reason = "firefox-permission-pre-request-popup"
        focus_reason = "firefox-permission-pre-request-focus"
        require(raw, "firefox-permission-pre-request-acquisition")
        require(self.fixture_selected(raw), "firefox-fixture")
        context, _, viewport = self.native_permission_window(raw)
        require(context is not None and context == self.permission_context, context_reason)
        self.preopen_focus(focus_reason)
        context, notification, _ = self.original_no_permission_offer(raw, requesting=True)
        root, content = popup(raw)
        require(root is not None and typed_bounds(root["rect"], positive=True) and in_view(root, viewport), popup_reason)
        proof = reviewed_popup_identity(root, content)
        observed = STAMP.fullmatch(proof[-1])
        require(observed is not None and observed.group(1) == stamp, popup_reason)
        # The earlier scroll established visibility. Match the complete reviewed
        # document now, including labelled fields below the current viewport.
        # A stable but different first sample cannot become the new baseline.
        labelled = [value(row) for row in content if row["role"] == "description value" and value(row)]
        require(sorted(labelled) == sorted((SOURCE, URL, proof[-1])), popup_reason)
        for role, expected in (("heading", TITLE), ("paragraph", EMPLOYER), ("paragraph", EXCERPT)):
            require(sum(row["role"] == role and value(row) == expected for row in content) == 1, popup_reason)
        try:
            instant = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
        except ValueError:
            raise CheckFailure(popup_reason) from None
        require(instant.isoformat(timespec="milliseconds").replace("+00:00", "Z") == stamp, popup_reason)
        forbidden = set(PERMISSION_ANSWERS) - {LOCAL_OFF}
        require(not any({row["name"], row["text"], row["description"]} & forbidden for row in content), popup_reason)
        target, = named(content, "Allow local delivery", BUTTONS)
        require(target.get("owner") == self.process.pid and isinstance(target.get("native_path"), str)
                and target["native_path"].startswith("/") and ENABLED <= target["states"]
                and typed_bounds(target["rect"], positive=True) and in_view(target, root["rect"]), focus_reason)

        def without_focus(row):
            return dict(row, states=row["states"] - {"FOCUSED"})

        focused = sorted((row for row in raw if "FOCUSED" in row["states"]), key=lambda row: row["path"])
        require(all(picker_descendant(next_row, row) for row, next_row in zip(focused, focused[1:])),
                focus_reason)
        require(not focused or focused[-1] is root or picker_descendant(focused[-1], root), focus_reason)
        focus_ancestors = tuple(without_focus(row) for row in native(raw) if picker_descendant(root, row))
        focus = tuple(row["path"] for row in focused)
        return PermissionRequestView((context, viewport), notification, proof, without_focus(target),
                                     tuple(without_focus(row) for row in content), focus_ancestors,
                                     focus, bool(focused and focused[-1] is target))

    @staticmethod
    def same_permission_request(left, right):
        require(left.context == right.context, "firefox-permission-pre-request-context")
        require(left.notification == right.notification, "firefox-permission-pre-request-notification")
        require(left.target == right.target, "firefox-permission-pre-request-focus")
        require((left.popup, left.content, left.focus_ancestors) == (right.popup, right.content, right.focus_ancestors),
                "firefox-permission-pre-request-popup")

    def grant_native_offer(self, original, stamp):
        reason = "firefox-permission-prompt"
        focus_reason = "firefox-permission-pre-request-focus"
        timeout = "firefox-permission-pre-request-focus-timeout"
        require(not self.permission_request_started, PERMISSION_OFFER_CHANGED)
        require(original, "firefox-permission-pre-request-acquisition")
        require(self.preopen_popup is not None and self.preopen_notification is not None and self.preopen_tree is not None,
                "firefox-permission-pre-request-notification")
        self.permission_context = permission_context(original, self.process.pid)
        require(self.permission_context is not None, "firefox-permission-pre-request-context")
        deadline = time.monotonic() + 15

        def fresh():
            require(time.monotonic() < deadline, timeout)
            result = self.permission_request_view(self.permission_snapshot(requesting=True), stamp)
            require(time.monotonic() < deadline, timeout)
            return result

        last = self.permission_request_view(original, stamp)
        before_tab = None
        for _ in range(24):
            current = fresh()
            self.same_permission_request(last, current)
            if last.focus != current.focus:
                require(before_tab is not None, focus_reason)
                last = current
                time.sleep(0.15)
                continue
            if before_tab is not None and (not current.focus or current.focus == before_tab):
                time.sleep(0.15)
                continue
            if current.at_target:
                final = fresh()
                self.same_permission_request(current, final)
                require(final.focus == current.focus and final.at_target, focus_reason)
                self.empty_notification = final.notification
                break
            require(current.focus, focus_reason)
            self.key("Tab", focus_reason)
            before_tab = current.focus
            time.sleep(0.15)
        else:
            raise CheckFailure(timeout)

        require(time.monotonic() < deadline, timeout)
        self.permission_request_started = True
        self.key("Return", reason)
        deadline = time.monotonic() + 15
        try:
            offer = self.wait_permission_offer(deadline)
        except CheckFailure as failed:
            if failed.reason != PERMISSION_OFFER_CHANGED:
                raise
            reason = "firefox-permission-request-offer-changed"
            # This handler is reached only after the physical Return succeeds.
            pregrant = FIREFOX_STEPS.index("firefox-native-grant-observed")
            if isinstance(failed, _PermissionOfferInterruption) and self.observations == list(FIREFOX_STEPS[:pregrant]):
                reason = failed.detail.value
            raise CheckFailure(reason) from None
        self.mark("firefox-native-grant-observed")
        self.permission_prior = offer
        self.click_permission_offer(offer, deadline)

    def popup_rows(self, rows):
        require(self.fixture_selected(rows), "firefox-fixture")
        root, content = popup(rows)
        if root:
            require(in_view(root, self.viewport()), "firefox-accessibility")
        return root, content

    def fresh_read_rows(self, raw):
        require(raw, PERMISSION_EVIDENCE)
        self.permission_clear(raw)
        root, content = self.popup_rows(raw)
        require(root is not None, PERMISSION_POPUP_ABSENT)
        require(not previous_delivery(content), "firefox-duplicate-send")
        require(not reviewed_listing(content), PERMISSION_CONFLICT)
        answer = permission_answer(content, root["rect"])
        require(answer == "allowed", answer)
        reason = unread_return_reason(content, root["rect"])
        require(reason is None, reason or PERMISSION_EVIDENCE)
        return root, content

    def focus(self, name, *, granted=False, requesting=False, sending=False):
        deadline = time.monotonic() + 15
        for _ in range(24):
            require(time.monotonic() < deadline, "firefox-focus")
            raw = self.permission_snapshot() if granted else self.snapshot()
            if requesting:
                self.require_no_permission_offer(raw)
            if sending:
                self.permission_clear(raw)
            root, rows = self.fresh_read_rows(raw) if granted else self.popup_rows(raw)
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

    def unread(self, rows):
        root, content = self.popup_rows(rows)
        if not root:
            return False
        viewport = root["rect"]
        if not control(content, "Read this listing", BUTTONS, viewport, "firefox-unread"):
            return False
        require(not named(content, "Listing details", ("heading",)) and not previous_delivery(content)
                and not named(content, "Send to Kareero", BUTTONS), "firefox-unread")
        feedback = visible_values(content, viewport, PERMISSION_ANSWER_ROLES)
        return LOCAL_OFF in feedback

    def read(self, *, granted=False):
        if granted:
            self.focus("Read this listing", granted=True)
            root, content = self.fresh_read_rows(self.permission_snapshot())
            require(control(content, "Read this listing", BUTTONS, root["rect"], "firefox-focus", focused=True),
                    "firefox-focus")
        else:
            self.focus("Read this listing")
        self.key("Return", "firefox-focus")

        def title_visible(rows):
            root, content = self.popup_rows(rows)
            return root and TITLE in visible_values(content, root["rect"], {"heading"})

        self.wait(title_visible, "firefox-listing-mismatch")
        return self.review()

    def grant(self, stamp):
        original = self.permission_snapshot(requesting=True)
        require(original, "firefox-permission-pre-request-acquisition")
        root, rows = self.popup_rows(original)
        require(root is not None, "firefox-permission-pre-request-popup")
        require(not named(rows, "Send to Kareero", BUTTONS) and not previous_delivery(rows), "firefox-duplicate-send")
        self.grant_native_offer(original, stamp)

        # A native prompt can close or recreate the extension popup. Never grant twice.
        deadline = time.monotonic() + 16
        absence = None
        reopened = False
        reviewed_seen = False
        reason = PERMISSION_EVIDENCE
        while time.monotonic() < deadline:
            raw = self.permission_snapshot()
            if not raw:
                require(self.return_menu_choice is None, return_menu_reason("acquisition"))
                # Before reopening, missing data cannot establish absence.
                absence = None
                reason = PERMISSION_EVIDENCE
            else:
                presentation, _ = self.observe_permission(raw)
                if presentation not in ("absent", PERMISSION_PROMPT_STALE):
                    require(self.return_menu_choice is None, return_menu_reason("notification-changed"))
                    absence = None
                    reason = PERMISSION_PROMPT_PRESENT if presentation == "live" else presentation
                    if presentation in (PERMISSION_OFFER_AMBIGUOUS, PERMISSION_OFFER_CHANGED):
                        raise CheckFailure(reason)
                    time.sleep(0.2)
                    continue
                root, content = self.popup_rows(raw)
                self.observe_return_menu(raw, root)
                if root is None:
                    reason = PERMISSION_PROMPT_STALE if presentation == PERMISSION_PROMPT_STALE else PERMISSION_POPUP_ABSENT
                    now = time.monotonic()
                    if absence is None:
                        absence = now
                    elif not reopened and now - absence >= 1.0:
                        try:
                            reopened = bool(self.open_popup(permission_deadline=deadline))
                        except FirefoxTreeIncomplete:
                            # Nothing was clicked. Start over with continuous complete absence.
                            reason = PERMISSION_EVIDENCE
                        absence = None
                        if reopened:
                            reviewed_seen = False
                else:
                    absence = None
                    require(not previous_delivery(content), "firefox-duplicate-send")
                    reviewed = reviewed_listing(content)
                    reviewed_seen = reviewed_seen or reviewed
                    viewport = root["rect"]
                    reason = permission_answer(content, viewport)
                    if reason == PERMISSION_EVIDENCE and presentation == PERMISSION_PROMPT_STALE:
                        reason = PERMISSION_PROMPT_STALE
                    if reason == "allowed":
                        if reviewed or reviewed_seen:
                            if reopened or not reviewed:
                                reason = PERMISSION_CONFLICT
                            elif not named(content, TITLE, ("heading",)):
                                reason = PERMISSION_EVIDENCE
                            else:
                                reason = "firefox-destination"
                                target = control(content, "Send to Kareero", BUTTONS, viewport, reason)
                                # Retain the automatically exposed choice before movement.
                                if visible_destination(content, viewport, target):
                                    require(self.review() == stamp, "firefox-listing-mismatch")
                                    self.permission_return = "retained"
                                    return stamp
                        else:
                            reason = unread_return_reason(content, viewport)
                            if reason is None:
                                stamp = self.read(granted=True)
                                self.permission_return = "fresh-read"
                                return stamp
            time.sleep(0.2)
        raise CheckFailure(reason)

    def send_once(self):
        require(not self.send_started and self.observations == list(FIREFOX_STEPS[:2]), "firefox-duplicate-send")
        self.navigate_fixture()
        self.capture_empty_notification_baseline()
        self.open_popup()
        self.wait(self.unread, "firefox-unread")
        self.mark("firefox-unread-preview")
        stamp = self.read()
        self.mark("firefox-listing-reviewed")
        stamp = self.grant(stamp)
        require(self.permission_return in ("retained", "fresh-read"), PERMISSION_EVIDENCE)
        self.mark("firefox-local-delivery-allowed")

        def ready(rows):
            self.permission_clear(rows)
            root, content = self.popup_rows(rows)
            require(root is not None and not previous_delivery(content), "firefox-duplicate-send")
            return control(content, "Send to Kareero", BUTTONS, root["rect"], "firefox-destination")

        self.wait(ready, "firefox-destination")
        self.focus("Send to Kareero", sending=True)
        raw = self.snapshot()
        self.permission_clear(raw)
        root, content = self.popup_rows(raw)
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
            if not root or not confirmed(content, root["rect"]):
                return None
            frames = [row for row in native(rows) if row["role"] == "frame" and "native_tree" in row]
            if not frames:
                return None
            matching = [frame for frame in frames if picker_descendant(root, frame)]
            require(len(frames) == len(matching) == 1, "firefox-unconfirmed-send")
            try:
                return receipt_branch(root, matching[0], self.process.pid)
            except CheckFailure:
                raise CheckFailure("firefox-unconfirmed-send") from None

        self.confirmed_receipt_branch = self.wait(result, "firefox-unconfirmed-send", seconds=20)
        self.mark("firefox-receipt-confirmed")
        return stamp

    def close_generation(self, reason):
        require(self.load_binding is not None and self.load_principal() == self.load_binding[0], reason)
        self.owned_generation(reason)
        try:
            require(os.getpgid(self.process.pid) == self.process.pid, reason)
        except OSError:
            raise CheckFailure(reason) from None

    def closing_surface(self, *, after_request=False, allow_unselected=False, bind_tabs=False,
                        reduced_question=False, verify_tabs=False):
        phase = "after" if after_request else "before"

        def refusal(detail):
            return f"firefox-close-{phase}-{detail}"

        generation = refusal("generation")
        window = refusal("window-focus")
        acquisition = refusal("tree-acquisition")
        viewport_reason = refusal("viewport")
        try:
            self.close_generation(generation)
            target = int(self.window, 16)
            before = self.owned_windows(window)
            if after_request and not before:
                raise FirefoxTreeIncomplete()
            require(len(before) == 1 and before[0][0] == self.window
                    and self.x_focus(window) == (target, target), window)
            try:
                rows = self.snapshot()
            except FirefoxTreeIncomplete:
                raise
            except CheckFailure as failed:
                reason = window if failed.reason == "firefox-window-identity" else acquisition
                raise CheckFailure(reason) from None
            if after_request and not rows:
                raise FirefoxTreeIncomplete()
            viewport = self.window_viewport(self.window, viewport_reason)
            self.close_generation(generation)
            require(self.owned_windows(window) == before and self.x_focus(window) == (target, target), window)
        except FirefoxTreeIncomplete:
            if after_request:
                raise
            raise CheckFailure(acquisition) from None
        require(rows and self.preopen_tree is not None, acquisition)
        chrome = native(rows)
        applications = [row for row in chrome if row["role"] == "application"]
        registration = refusal("application-registration")
        # Native identities exclude only the positions within the AT-SPI desktop.
        require(len(applications) == 1 and self.preopen_notification is not None, registration)
        original = self.preopen_notification[0]
        app = applications[0]
        require(app.get("registration") == original[0]
                and native_identity(app)[1:] == original[1][1:], registration)
        name = bounded_application_name(app.get("raw_application_name"))
        require(name is not None and name == self.preopen_application_name, refusal("application-name"))
        frames = [row for row in chrome if row["role"] == "frame" and VISIBLE <= row["states"]]
        frame_reason = refusal("frame-caption")
        if after_request and not frames:
            raise FirefoxTreeIncomplete()
        require(len(frames) == 1, frame_reason)
        frame = frames[0]
        require(picker_descendant(frame, app) and native_identity(frame)[1:] == original[2][1:]
                and frame.get("caption") == original[3] == before[0][4], frame_reason)
        require(quit_contains({"rect": viewport, "states": VISIBLE}, frame), viewport_reason)
        frame["client_rect"] = viewport
        if after_request and "native_tree" not in frame:
            raise FirefoxTreeIncomplete()
        require("native_tree" in frame, acquisition)
        context = (app["registration"], native_identity(app), native_identity(frame), frame["caption"])
        selected = refusal("tab-selection")
        tree = native_menu_tree(rows, context, self.process.pid, refusal("native-topology"),
                                selection_reason=selected, allow_unselected=after_request and (allow_unselected or reduced_question))
        tabs = [row for row in chrome if row["role"] == "page tab"]
        require(not any("SELECTED" in row["states"] and not VISIBLE <= row["states"] for row in tabs), selected)
        original = self.preopen_tree.selected
        require(tree.selected in (None, original), selected)
        present = native_tab_inventory(tree)
        expected = native_tab_inventory(self.preopen_tree)
        retiring = after_request and (allow_unselected or reduced_question) and present < expected
        second = after_request and not allow_unselected
        second_reason = "firefox-close-after-tab-second-inventory"
        inventory_reason = (second_reason if second else "firefox-close-after-tab-set") if after_request else (
            refusal("tab-inventory"))
        require(present == expected or retiring, inventory_reason)
        if bind_tabs or verify_tabs or after_request or tree.selected is None:
            row_reason = second_reason if second else refusal("tab-row")
            visible_tabs = {identity: (path, visible) for path, identity, visible in tree.nodes if identity in present}
            witnessed = {(*native_identity(row)[1:], row["role"]): row for row in tabs}
            require(len(witnessed) == len(tabs) and witnessed.keys() == present
                    and all(row.get("owner") == self.process.pid and row["path"] == visible_tabs[identity][0]
                            and (VISIBLE <= row["states"]) == visible_tabs[identity][1]
                            for identity, row in witnessed.items()), row_reason)
            if original in present:
                require(visible_tabs[original][1] and witnessed[original]["name"] == TITLE, selected)
            visibility = {identity: visible for identity, (_, visible) in visible_tabs.items()}
            if bind_tabs:
                require(not after_request and tree.selected == original, selected)
                self.quit_tab_binding = visibility
                self.quit_tab_states = {identity: frozenset(row["states"] & (VISIBLE | {"SELECTED"}))
                                        for identity, row in witnessed.items()}
            if after_request:
                require(self.quit_tab_binding is not None, inventory_reason)
                require(all(self.quit_tab_binding.get(identity) is visible for identity, visible in visibility.items()),
                        second_reason if second else "firefox-close-after-tab-visibility")
        return rows, frame, tree

    def close_permission_clear(self, rows, frame, reason):
        try:
            state, _ = permission_offer(rows, frame["rect"], self.process.pid, detailed=True)
            empty = before_native_permission(rows, state)
            original = self.preopen_notification[1]
            require(empty is None or original is not None and
                    empty.identity[1:] == original.identity[1:], reason)
        except CheckFailure:
            raise CheckFailure(reason) from None

    def prequit_permission_clear(self, rows, frame, tree, stage):
        def refusal(detail):
            return CLOSE_PERMISSION + detail

        def competing(detail):
            return firefox_quit_permission_refusal(stage, detail)

        def clear_fragments(chrome):
            require(not any(native_permission_fragments(chrome)), competing(QuitPermissionReason.FRAGMENT))
            require(not any(row.get("permission_marks") for row in chrome), competing(QuitPermissionReason.STRUCTURAL_MARK))

        prior = self.permission_prior
        require(prior is not None and self.permission_request_started and self.permission_click_started
                and self.permission_click_completed, refusal("departure"))
        notices = close_notification_inventory(rows, tree, refusal("evidence"))
        viewport = frame.get("client_rect")
        require(typed_bounds(viewport, positive=True), refusal("evidence"))
        # The complete close observation already verified the physical frame,
        # native registration and selected tab. Only the desktop index may move.
        index = prior.context[1][0][0]
        if frame["path"][0] != index:
            rows = permission_rows_at(rows, index)
            tree = NativeMenuTree(tuple(((index, *path[1:]), identity, visible)
                                        for path, identity, visible in tree.nodes), tree.selected)
            notices = close_notification_inventory(rows, tree, refusal("evidence"))
        context = permission_context(rows, self.process.pid)
        require(context == prior.context, refusal("identity"))
        chrome = native(rows)
        require(not disputed_permission_window(chrome, context), competing(QuitPermissionReason.WINDOW))
        original = self.completed_permission_blank()
        known = {prior.notification[1:]}
        if original is not None:
            known.add(original.identity[1:])
        if len(notices) == 1 and original is None:
            require(native_identity(notices[0])[1:] in known, refusal("identity"))
        unknown = [notice for notice in notices if native_identity(notice)[1:] not in known]
        if unknown:
            scope = QuitNoticeScope.SOLE if len(notices) == 1 else QuitNoticeScope.ADDITIONAL
            late = (self.close_started and stage is QuitPermissionStage.BEFORE_DISMISSAL
                    and scope is QuitNoticeScope.ADDITIONAL)
            evidence = {quit_notice_evidence(rows, chrome, tree, notice, self.process.pid, viewport,
                                             prior, self.permission_departure, late=late) for notice in unknown}
            # Keep the original refusal decision before refining its published category.
            coarse = {QuitNoticeEvidence.PERMISSION_AMBIGUOUS if isinstance(item, LateQuitNoticeEvidence) else item
                      for item in evidence}
            if len(coarse) == 1:
                category = next(iter(coarse))
            elif coarse.intersection(QUIT_PERMISSION_PRESENTATIONS):
                category = QuitNoticeEvidence.PERMISSION_AMBIGUOUS
            else:
                category = QuitNoticeEvidence.AMBIGUOUS
            if late and category is QuitNoticeEvidence.PERMISSION_AMBIGUOUS and not evidence.intersection(
                    {QuitNoticeEvidence.AMBIGUOUS, QuitNoticeEvidence.PERMISSION_AMBIGUOUS}):
                detail = LateQuitNoticeEvidence.MIXED_EVIDENCE if len(evidence) > 1 else next(iter(evidence))
                if isinstance(detail, LateQuitNoticeEvidence):
                    raise CheckFailure(firefox_late_quit_notice_refusal(detail))
            raise CheckFailure(firefox_quit_notice_refusal(stage, scope, category))
        if not notices:
            clear_fragments(chrome)
            require_no_retired_permission_branch(tree, prior, None, refusal("departure"))
            return

        baseline = (original, (self.preopen_tree,)) if original is not None else None
        if baseline is not None and self.preopen_popup is not None:
            baseline = original, (*baseline[1], self.preopen_popup[1])
        if len(notices) == 1 and original is not None and native_identity(notices[0])[1:] == original.identity[1:]:
            notice = notices[0]
            nested = any(descends(row, notice) for row in rows)
            if not nested:
                try:
                    empty = self.original_permission_blank(rows, tree, notice, refusal("evidence"))
                except CheckFailure:
                    raise CheckFailure(refusal("evidence")) from None
                clear_fragments(chrome)
                require_no_retired_permission_branch(tree, prior, empty, refusal("departure"))
                if prior.pair is not None:
                    state, _ = permission_offer(rows, viewport, self.process.pid, prior, baseline=baseline, detailed=True)
                    require(state == "paired-departed", refusal("departure"))
                return

        state, _ = permission_offer(rows, viewport, self.process.pid, prior, baseline=baseline, detailed=True)
        require(state != "live", refusal("live"))
        require(state != PERMISSION_OFFER_CHANGED, refusal("identity"))
        require(state not in FIREFOX_OFFER_DISPUTES and state not in FIREFOX_PAIRED_OFFER_DISPUTES,
                competing(QuitPermissionReason.RETAINED_OFFER))
        require(state == PERMISSION_PROMPT_STALE, refusal("evidence"))
        require(self.permission_departure is not None and
                all(proof[0] == prior for proof in self.permission_departure), refusal("departure"))
        notice = notices[0]
        expected = {(identity, role, name) for identity, role, name, *_ in prior.evidence}
        scope = [row for row in chrome if row is notice or descends(row, notice)]
        require(all(not row["states"] & (PERMISSION_ACTIVE_STATES | PERMISSION_INTERACTIVE_STATES)
                    and (native_identity(row), row["role"], row["name"]) in expected for row in scope)
                and {row["path"] for row in scope} ==
                {path for path, _, _ in tree.nodes if path[:len(notice["path"])] == notice["path"]}, refusal("evidence"))

    def close_selection_lost(self, rows, frame, tree):
        self.close_permission_clear(rows, frame, CLOSE_QUESTION)
        surfaces = {"dialog", "file chooser", "alert", "menu", "popup menu", "notification",
                    "panel", "internal frame", "document web"}
        original = {(identity, visible) for _, identity, visible in self.preopen_tree.nodes
                    if identity[2] in surfaces}
        require(all((identity, visible) in original for _, identity, visible in tree.nodes
                    if identity[2] in surfaces), CLOSE_QUESTION)

    def close_panel(self, surface, *, stage=QuitPermissionStage.BEFORE_DISMISSAL):
        rows, frame, tree = surface
        require(self.confirmed_receipt_branch is not None, "firefox-close-before-panel-identity")
        self.prequit_permission_clear(rows, frame, tree, stage)
        try:
            root, content = popup(rows)
        except CheckFailure:
            raise CheckFailure("firefox-close-before-panel-identity") from None
        visible_baseline = {identity for _, identity, visible in self.preopen_tree.nodes if visible}
        prefix = root["path"] if root is not None else ()
        panels = {"panel", "internal frame", "menu", "popup menu", "dialog", "file chooser", "alert", "document web"}
        for path, identity, visible in tree.nodes:
            if visible and identity not in visible_baseline and identity[2] in panels:
                require(prefix and identity[1] == self.process.pid
                        and (path[:len(prefix)] == prefix or prefix[:len(path)] == path),
                        "firefox-close-before-panel-surface")
        require(not any(row["role"] in {"dialog", "file chooser", "popup menu", "alert"}
                        and row["states"] & {"ACTIVE", "FOCUSED", "SHOWING"} for row in native(rows)),
                "firefox-close-before-panel-surface")
        viewport = frame.get("client_rect", frame["rect"])
        if root is None:
            if self.confirmed_receipt_branch:
                original = self.confirmed_receipt_branch[-1]
                require(not any(identity == original for _, identity, _ in tree.nodes),
                        "firefox-close-before-panel-identity")
            documents = named(rows, TITLE, ("document web",))
            reason = "firefox-close-before-panel-fixture"
            require(len(documents) == 1 and picker_descendant(documents[0], frame)
                    and (*native_identity(documents[0])[1:], "document web") in visible_baseline
                    and in_view(documents[0], viewport), reason)
            page = [row for row in rows if picker_descendant(row, documents[0])]
            require(TITLE in visible_values(page, viewport, {"heading"})
                    and {EMPLOYER, EXCERPT} <= visible_values(page, viewport, {"paragraph"}), reason)
            return None
        reason = "firefox-close-before-panel-identity"
        try:
            branch = receipt_branch(root, frame, self.process.pid)
        except CheckFailure:
            raise CheckFailure(reason) from None
        require(branch == self.confirmed_receipt_branch and in_view(root, viewport)
                and all(picker_descendant(row, root) for row in content), reason)
        reason = "firefox-close-before-panel-receipt"
        try:
            settled = confirmed(content, root["rect"])
        except CheckFailure:
            raise CheckFailure(reason) from None
        require(settled, reason)
        return branch

    def close_key(self, key):
        try:
            self.key(key, CLOSE_INPUT)
        except CheckFailure:
            raise CheckFailure(CLOSE_INPUT) from None

    def request_close(self, deadline):
        require(time.monotonic() < deadline, CLOSE_DEADLINE)
        self.close_generation("firefox-close-before-generation")
        reason = "firefox-close-before-window-focus"
        window = self.window
        require(isinstance(window, str) and re.fullmatch(r"0x[0-9a-fA-F]{1,8}", window), reason)
        target = int(window, 16)
        windows = self.owned_windows(reason)
        require(target > 1 and len(windows) == 1 and windows[0][0] == window
                and windows[0][2] == str(self.process.pid), reason)
        require(self.x_focus(reason) == (target, target), reason)
        self.close_generation("firefox-close-before-generation")

        remaining = deadline - time.monotonic()
        require(remaining > 0, CLOSE_DEADLINE)
        try:
            subprocess.run(("wmctrl", "-ic", window), capture_output=True, check=True, timeout=min(8, remaining))
        except (OSError, subprocess.SubprocessError):
            raise CheckFailure(CLOSE_INPUT) from None
        require(time.monotonic() < deadline, CLOSE_DEADLINE)

    def close_grace(self, deadline):
        try:
            return self.process.wait(timeout=max(0, min(2, deadline - time.monotonic())))
        except subprocess.TimeoutExpired:
            return None

    def finish_close(self, deadline, *, timeout_reason=CLOSE_DEADLINE):
        try:
            status = self.process.wait(timeout=max(0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            raise CheckFailure(timeout_reason) from None
        self.confirm_closed(status)

    def confirm_closed(self, status):
        require(status == 0, CLOSE_EXIT)
        self.require_retired()
        self.closed = True
        self.mark("firefox-closed")

    def quit_warning_tabs(self, rows, tree, reason):
        # closing_surface has already joined these paths to exact owned native rows.
        tabs = {row["path"]: row for row in native(rows) if row["role"] == "page tab"}
        proof = tuple((path, identity, visible, tabs[path]["name"],
                       frozenset(tabs[path]["states"] & (VISIBLE | {"SELECTED"})))
                      for path, identity, visible in tree.nodes if identity[2] == "page tab")
        require(all(self.quit_tab_states.get(identity) == states for _, identity, _, _, states in proof),
                reason)
        return proof

    def dismiss_receipt(self):
        eligible = (not self.handoff_started and not self.closed and not self.close_started
                    and self.send_started and self.process is not None and self.process.poll() is None
                    and self.observations == list(FIREFOX_STEPS[:-2]))
        self.handoff_started = True
        self.handoff_complete = False
        require(eligible, "firefox-handoff-state")

        def panel_at(stage):
            return self.close_panel(self.closing_surface(verify_tabs=True), stage=stage)

        try:
            panel = panel_at(QuitPermissionStage.BEFORE_DISMISSAL)
            if panel is not None:
                self.close_key("Escape")
                deadline = time.monotonic() + 5
                while True:
                    live_panel = panel_at(QuitPermissionStage.AFTER_DISMISSAL)
                    if live_panel is None:
                        break
                    require(live_panel == panel, "firefox-close-before-panel-identity")
                    require(time.monotonic() < deadline, "firefox-close-before-panel-dismissal")
                    time.sleep(0.12)
            require(panel_at(QuitPermissionStage.FINAL) is None, "firefox-close-before-panel-reappearance")
        except CheckFailure as failed:
            reason = FIREFOX_HANDOFF_REASONS.get(failed.reason) if isinstance(failed.reason, str) else None
            raise CheckFailure(reason or "firefox-handoff-surface") from None
        self.mark("firefox-receipt-dismissed")
        self.handoff_complete = True

    def close(self):
        require(not self.closed and not self.close_started and self.send_started and self.process is not None
                and self.handoff_started and self.handoff_complete
                and self.observations == list(FIREFOX_STEPS[:-1]), CLOSE_BROWSER)
        self.close_started = True
        self.close_generation("firefox-close-before-generation")
        try:
            self.activate()
        except CheckFailure:
            raise CheckFailure("firefox-close-before-reactivation") from None
        require(self.close_panel(self.closing_surface(verify_tabs=True)) is None,
                "firefox-close-before-panel-reappearance")
        require(self.close_panel(self.closing_surface(bind_tabs=True), stage=QuitPermissionStage.FINAL) is None,
                "firefox-close-before-panel-reappearance")
        deadline = time.monotonic() + 20
        self.request_close(deadline)
        status = self.close_grace(deadline)
        if status is not None:
            self.confirm_closed(status)
            return
        while self.process.poll() is None and time.monotonic() < deadline:
            try:
                rows, frame, tree = self.closing_surface(after_request=True, allow_unselected=True)
            except FirefoxTreeIncomplete:
                # The browser may already have taken the direct exit route.
                self.finish_close(deadline, timeout_reason=CLOSE_TREE_LOST)
                return
            prompt = quit_prompt(rows, frame, tree, self.process.pid)
            missing_tabs = native_tab_inventory(self.preopen_tree) - native_tab_inventory(tree)
            if prompt is None and (missing_tabs or tree.selected is None):
                reason = "firefox-close-after-tab-retirement-timeout" if missing_tabs else CLOSE_SELECTION_LOST
                self.close_selection_lost(rows, frame, tree)
                self.finish_close(deadline, timeout_reason=reason)
                return
            if prompt is not None:
                if missing_tabs:
                    reason = reduced_quit_refusal(
                        self.preopen_tree.selected, tree.selected, missing_tabs, self.quit_tab_states)
                    if reason is not None:
                        raise CheckFailure(reason)
                else:
                    require(tree.selected is not None, CLOSE_SELECTION_LOST)
                tab_proof = self.quit_warning_tabs(rows, tree, "firefox-close-after-tab-visibility")
                second_inventory = "firefox-close-after-tab-second-inventory"
                try:
                    if missing_tabs:
                        rows, frame, tree = self.closing_surface(after_request=True, reduced_question=True)
                    else:
                        rows, frame, tree = self.closing_surface(after_request=True)
                except FirefoxTreeIncomplete:
                    raise CheckFailure(CLOSE_TREE_LOST) from None
                require(tree.selected == self.preopen_tree.selected
                        and self.quit_warning_tabs(rows, tree, second_inventory) == tab_proof,
                        second_inventory)
                require(quit_prompt(rows, frame, tree, self.process.pid, stage=QuitChoiceStage.SECOND) == prompt,
                        CLOSE_QUESTION)
                require(time.monotonic() < deadline, CLOSE_DEADLINE)
                if self.process.poll() is None:
                    self.close_key("Return")
                break
            time.sleep(0.12)
        self.finish_close(deadline)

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
