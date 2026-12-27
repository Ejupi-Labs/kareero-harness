"""Resolve installed controls by visible accessible ownership, then use keys."""

from collections.abc import Callable
from time import monotonic, sleep
from typing import Protocol, TypedDict

from journey_protocol import JourneyFailure, KeyboardFailure, NativeReadFailure, Target


class AccessibleRow(TypedDict):
    path: tuple[int, ...]
    role: str
    name: str
    text: str
    states: set[str]
    identity: object
    rect: tuple[int, int, int, int] | None
    labelled_by: str | None
    xml_roles: str


class Driver(Protocol):
    def snapshot(self) -> list[AccessibleRow]: ...
    def client(self) -> tuple[int, int, int, int]: ...
    def key(self, key: str) -> None: ...
    def type_text(self, value: str) -> None: ...


_ROLES = {
    "heading": {"heading"},
    "button": {"button", "push button"},
    "entry": {"entry", "text"},
    "checkbox": {"check box"},
    "text": {"paragraph", "static", "label", "text"},
    "article": {"article"},
    "listitem": {"list item"},
    "list": {"list", "description list"},
    "region": {"landmark", "section", "panel"},
    "status": {"status bar", "section", "paragraph"},
    "term": {"description term", "term"},
    "definition": {"description value", "definition"},
}
_SEMANTIC_ROLES = {"article", "listitem", "list", "term", "definition", "region", "status"}
# AT-SPI can mark a web document and its enclosing native containers in
# addition to the actual focused control. Only native roles count here.
_FOCUS_CONTAINERS = frozenset({
    "frame", "scroll pane", "document web", "web document", "document frame",
    "panel", "section", "filler",
})
_OBJECT = "\ufffc"
_POLL_INTERVAL = 0.025


def _matches(model: Target, name: str) -> bool:
    if isinstance(model.name, str):
        return name == model.name
    return model.name.fullmatch(name) is not None


def _descends(path: tuple[int, ...], parent: tuple[int, ...]) -> bool:
    return len(path) > len(parent) and path[:len(parent)] == parent


def _role(row: AccessibleRow, expected: str) -> bool:
    native = row["role"]
    xml_roles = row["xml_roles"].split()
    if expected == "entry":
        return native in _ROLES[expected] and "EDITABLE" in row["states"]
    if expected == "text":
        return native in _ROLES[expected] and "EDITABLE" not in row["states"]
    if expected in ("region", "status"):
        dedicated = "landmark" if expected == "region" else "status bar"
        return native == dedicated or (native in _ROLES[expected] and expected in xml_roles)
    return native in _ROLES.get(expected, ()) or (
        expected in _SEMANTIC_ROLES and expected in xml_roles
    )


class _OwnerUnavailable(KeyboardFailure):
    def __init__(self):
        super().__init__("scope", "no-match")


class _Frame:
    def __init__(self, rows: list[AccessibleRow]):
        self.rows = {row["path"]: row for row in rows}
        if len(self.rows) != len(rows):
            raise KeyboardFailure("observation", "inventory")
        self.children: dict[tuple[int, ...], list[AccessibleRow]] = {}
        for path, row in self.rows.items():
            self.children.setdefault(path[:-1], []).append(row)
        for group in self.children.values():
            group.sort(key=lambda row: row["path"])

    def focused_leaf(self) -> AccessibleRow | None:
        focused = [row for row in self.rows.values() if "FOCUSED" in row["states"]]
        leaves = [row for row in focused if row["role"] not in _FOCUS_CONTAINERS]
        if len(leaves) != 1:
            return None
        leaf = leaves[0]
        path = leaf["path"]
        root = self.rows.get(())
        if not path or root is None or root["role"] != "frame":
            return None
        chain = [self.rows.get(path[:depth]) for depth in range(len(path) + 1)]
        for node in chain:
            if node is None or node["identity"] is None or (
                node is not leaf and ("EDITABLE" in node["states"] or (node is not root and node["role"] == "frame"))
            ):
                return None
            if sum(other["identity"] == node["identity"] for other in self.rows.values()) != 1:
                return None
        if any(row is not leaf and (
            row["role"] not in _FOCUS_CONTAINERS or not _descends(path, row["path"])
        ) for row in focused):
            return None
        return leaf

    def focus_path(self, row: AccessibleRow) -> tuple[object, ...]:
        path = row["path"]
        return tuple(self.rows[path[:depth]]["identity"] for depth in range(len(path) + 1))

    def visible(self, row: AccessibleRow) -> bool:
        if "VISIBLE" not in row["states"]:
            return False
        path = row["path"]
        return not any(
            "COLLAPSED" in ancestor["states"]
            for depth in range(len(path))
            if (ancestor := self.rows.get(path[:depth])) is not None
        )

    def _carrier(self, row: AccessibleRow) -> str | None:
        text, name = row["text"], row["name"]
        if text and name and name != text and _OBJECT not in text:
            return None
        content = text or name
        children = [
            child for child in self.children.get(row["path"], ())
            if self.visible(child)
        ]
        if not children:
            return None if _OBJECT in content else content
        if any(not _role(child, "text") for child in children):
            return None
        fragments = []
        for child in children:
            if self.children.get(child["path"]):
                return None
            value = child["text"] or child["name"]
            if not value or _OBJECT in value or (child["text"] and child["name"] and child["text"] != child["name"]):
                return None
            fragments.append(value)
        if _OBJECT in content:
            if content.count(_OBJECT) != len(fragments):
                return None
            segments = content.split(_OBJECT)
            text = "".join(left + value for left, value in zip(segments, fragments)) + segments[-1]
            return text if not name or name in (content, text) else None
        if not content:
            # One leaf can carry a native paragraph or description node.
            return fragments[0] if len(fragments) == 1 else None
        remainder = content
        for fragment in fragments:
            _, found, remainder = remainder.partition(fragment)
            if not found:
                return None
        return content

    def _value(self, row: AccessibleRow, target: Target) -> str | None:
        if target.role in ("text", "term", "definition", "status", "heading"):
            return self._carrier(row)
        name, label = row["name"], row["labelled_by"]
        if label and name and label != name:
            return None
        return label or name

    def _definition(self, row: AccessibleRow, target: Target, unavailable: Callable[[], None] | None) -> bool:
        if target.anchor is None:
            return False
        parent_path = row["path"][:-1]
        parent = self.rows.get(parent_path)
        if parent is None or not _role(parent, "list") or not self.visible(parent):
            return False
        group = self.children[parent_path]
        index = group.index(row)
        if index == 0:
            return False
        term = group[index - 1]
        if not self._match(term, target.anchor, unavailable):
            return False
        if index + 1 < len(group) and not _role(group[index + 1], "term"):
            return False
        return sum(self._match(node, target.anchor) for node in group) == 1

    def _match(self, row: AccessibleRow, target: Target, unavailable: Callable[[], None] | None = None) -> bool:
        if not _role(row, target.role) or not self.visible(row):
            return False
        name = self._value(row, target)
        if name is None:
            if unavailable is not None:
                unavailable()
            return False
        if not _matches(target, name):
            return False
        if target.role == "definition":
            return self._definition(row, target, unavailable)
        if target.anchor is not None:
            return len(self.find(target.anchor, row["path"])) == 1
        return True

    def find(
        self, target: Target, scope: tuple[int, ...] | None = None, *,
        unavailable: Callable[[], None] | None = None,
    ) -> list[AccessibleRow]:
        for owner in target.within:
            owners = self.find(owner, scope)
            if not owners:
                raise _OwnerUnavailable()
            if len(owners) != 1:
                raise KeyboardFailure("scope", "ambiguous")
            scope = owners[0]["path"]
        candidates = [
            row for path, row in self.rows.items()
            if (scope is None or _descends(path, scope)) and self._match(row, target, unavailable)
        ]
        if target.role == "text":
            # A native paragraph and its single immediate leaf can echo one
            # text carrier. Peers and multiple distinct leaves stay ambiguous.
            paths = {row["path"] for row in candidates}
            candidates = [
                row for row in candidates if not (
                    row["path"][:-1] in paths and len(self.children[row["path"][:-1]]) == 1
                )
            ]
        return candidates

    def value(self, row: AccessibleRow, target: Target) -> str:
        value = self._value(row, target)
        if value is None:
            raise KeyboardFailure("observation", "unavailable")
        return value


class KeyboardWindow:
    def __init__(
        self, driver: Driver, before_confirm: Callable[[], None], *,
        observation_timeout: float = 6, tab_limit: int = 90,
    ):
        self._driver = driver
        self._start_confirmation = before_confirm
        self._observation_timeout = observation_timeout
        self._tab_limit = tab_limit
        self._confirmation_started = False
        self._checking_action_scope = False

    def _frame(self) -> _Frame:
        return _Frame(self._driver.snapshot())

    def _observed(self, target: Target, *, passive: bool = False) -> tuple[_Frame, AccessibleRow]:
        deadline = monotonic() + self._observation_timeout
        value_unavailable = False

        # A visible candidate of the requested role can have an unusable
        # value. It cannot establish the expected identity.
        def mark_unavailable():
            nonlocal value_unavailable
            value_unavailable = True

        while True:
            try:
                frame = self._frame()
            except NativeReadFailure as error:
                if not passive or not error.transition:
                    raise
                remaining = deadline - monotonic()
                if remaining <= 0:
                    raise
                sleep(min(_POLL_INTERVAL, remaining))
                if monotonic() >= deadline:
                    raise
                continue
            value_unavailable = False
            try:
                matches = frame.find(target, unavailable=mark_unavailable)
            except _OwnerUnavailable:
                matches = []
            if len(matches) == 1:
                if monotonic() >= deadline:
                    raise NativeReadFailure("native-limit")
                return frame, matches[0]
            if len(matches) > 1:
                raise KeyboardFailure("observation", "ambiguous")
            remaining = deadline - monotonic()
            if remaining > 0:
                sleep(min(_POLL_INTERVAL, remaining))
                if monotonic() < deadline:
                    continue
            detail = "unavailable" if value_unavailable else "no-match"
            raise KeyboardFailure("observation", detail)

    def _inside(self, row: AccessibleRow) -> bool:
        if row["rect"] is None:
            return False
        left, top, width, height = row["rect"]
        x, y, window_width, window_height = self._driver.client()
        return (
            width > 0 and height > 0 and x <= left and y <= top
            and left + width <= x + window_width and top + height <= y + window_height
        )

    def _ready(self, focused: AccessibleRow | None, row: AccessibleRow) -> bool:
        return (
            focused is row
            and {"VISIBLE", "SHOWING", "FOCUSED", "ENABLED", "SENSITIVE"} <= row["states"]
            and self._inside(row)
        )

    def observe(self, target: Target, *, require_focus: bool = False) -> str:
        frame, row = self._observed(target, passive=not require_focus and not self._checking_action_scope)
        if require_focus and not self._ready(frame.focused_leaf(), row):
            raise KeyboardFailure("control", "recheck")
        return frame.value(row, target)

    def assert_absent(self, target: Target) -> None:
        if self._frame().find(target):
            raise KeyboardFailure("observation", "present")

    def _reach(self, target: Target) -> tuple[AccessibleRow, tuple[object, ...]]:
        frame, row = self._observed(target)
        seen = []
        original_frame = None
        for step in range(self._tab_limit + 1):
            focused = frame.focused_leaf()
            if focused is None or focused["identity"] in seen:
                break
            # A different focus branch can be a valid Tab destination.
            # The original native window must own the complete traversal.
            root = frame.rows[()]["identity"]
            if step == 0:
                original_frame = root
            elif root != original_frame:
                break
            if self._ready(focused, row):
                return row, frame.focus_path(row)
            if step == self._tab_limit:
                break
            seen.append(focused["identity"])
            self._driver.key("Tab")
            sleep(_POLL_INTERVAL)
            frame = self._frame()
            try:
                matches = frame.find(target)
            except KeyboardFailure as error:
                raise KeyboardFailure(error.reason, "reach") from None
            if len(matches) != 1 or matches[0]["identity"] != row["identity"] or matches[0]["path"] != row["path"]:
                break
            row = matches[0]
        raise KeyboardFailure("control", "reach")

    def _recheck(
        self, target: Target, original: tuple[AccessibleRow, tuple[object, ...]],
    ) -> AccessibleRow:
        before, path = original
        frame = self._frame()
        try:
            matches = frame.find(target)
        except KeyboardFailure as error:
            raise KeyboardFailure(error.reason, "recheck") from None
        if len(matches) != 1:
            raise KeyboardFailure("control", "recheck")
        row = matches[0]
        if (
            row["path"] != before["path"] or row["identity"] != before["identity"]
            or not self._ready(frame.focused_leaf(), row) or frame.focus_path(row) != path
        ):
            raise KeyboardFailure("control", "recheck")
        return row

    def activate(
        self, target: Target, *, scope_guard: Callable[[], None] | None = None, confirm: bool = False,
    ) -> None:
        if target.role != "button":
            raise JourneyFailure("control")
        row = self._reach(target)
        if scope_guard is not None:
            # Positive reads inside this guard are part of authorizing the
            # pending Return. A lost frame cannot be replaced here.
            previous = self._checking_action_scope
            self._checking_action_scope = True
            try:
                scope_guard()
            finally:
                self._checking_action_scope = previous
        self._recheck(target, row)
        if confirm:
            self.before_confirm()
        self._driver.key("Return")

    def enter(self, target: Target, value: str) -> None:
        if target.role != "entry" or any(ord(char) < 32 for char in value):
            raise JourneyFailure("control")
        row = self._reach(target)
        self._driver.key("ctrl+a")
        self._recheck(target, row)
        self._driver.type_text(value)
        if self._recheck(target, row)["text"] != value:
            raise KeyboardFailure("control", "changed")

    def toggle(self, target: Target, checked: bool) -> None:
        if target.role != "checkbox":
            raise JourneyFailure("control")
        row = self._reach(target)
        if ("CHECKED" in row[0]["states"]) == checked:
            return
        self._driver.key("space")
        if ("CHECKED" in self._recheck(target, row)["states"]) != checked:
            raise KeyboardFailure("control", "changed")

    def select(self, target: Target, label: str) -> None:
        # The installed journey keeps the native default selects. Review checks
        # their actual values without emitting keyboard input to a popup.
        raise JourneyFailure("control")

    def before_confirm(self) -> None:
        if self._confirmation_started:
            raise JourneyFailure("phase")
        self._confirmation_started = True
        self._start_confirmation()
