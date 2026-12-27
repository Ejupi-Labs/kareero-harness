"""Resolve installed controls by visible accessible ownership, then use keys."""

from collections.abc import Callable
from dataclasses import dataclass
from time import monotonic, sleep
from typing import NotRequired, Protocol, TypedDict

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
    label_path: NotRequired[tuple[int, ...]]
    xml_roles: str


class Driver(Protocol):
    def snapshot(self) -> list[AccessibleRow]: ...
    def client(self) -> tuple[int, int, int, int]: ...
    def key(self, key: str) -> None: ...
    def keyboard_owner(self) -> bool: ...
    def keyboard_entry_tab(self, before_input: Callable[[], None]) -> None: ...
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
_DOCUMENT_ROLES = frozenset({"document web", "web document"})
_TODAY = Target("heading", "Today")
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

    def _chain(self, leaf: AccessibleRow, failed: Callable[[str], None] | None = None) -> list[AccessibleRow] | None:
        def report(detail: str) -> None:
            if failed is not None:
                failed(detail)

        path = leaf["path"]
        root = self.rows.get(())
        if not path or root is None or root["role"] != "frame":
            report("root-window" if root is not None and root["role"] == "window" else "root-other")
            return None
        chain = []
        for depth in range(len(path) + 1):
            node = self.rows.get(path[:depth])
            if node is None or node["identity"] is None:
                report("owner-binding")
                return None
            if node is not leaf:
                if "EDITABLE" in node["states"]:
                    report("owner-editable")
                    return None
                if node is not root and node["role"] == "frame":
                    report("owner-ancestry")
                    return None
            if sum(other["identity"] == node["identity"] for other in self.rows.values()) != 1:
                report("owner-binding")
                return None
            chain.append(node)
        return chain

    def owns_focus(self, leaf: AccessibleRow) -> bool:
        return all(
            row is leaf or (
                row["role"] in _FOCUS_CONTAINERS and "EDITABLE" not in row["states"]
                and _descends(leaf["path"], row["path"])
            )
            for row in self.rows.values() if "FOCUSED" in row["states"]
        )

    def focused_leaf(self) -> AccessibleRow | None:
        leaves = [
            row for row in self.rows.values()
            if "FOCUSED" in row["states"] and row["role"] not in _FOCUS_CONTAINERS
        ]
        if len(leaves) != 1:
            return None
        leaf = leaves[0]
        return leaf if self._chain(leaf) and self.owns_focus(leaf) else None

    def binding(self, row: AccessibleRow, failed: Callable[[str], None] | None = None) -> tuple | None:
        chain = self._chain(row, failed)
        if chain is None:
            return None
        if "EDITABLE" in row["states"]:
            if failed is not None:
                failed("owner-editable")
            return None
        return tuple((node["path"], node["identity"], node["role"]) for node in chain)

    def today_document(
        self, action: AccessibleRow, original_heading: tuple | None, heading_failure: str,
    ) -> tuple[AccessibleRow, tuple]:
        documents = [row for row in self.rows.values() if row["role"] in _DOCUMENT_ROLES]
        if len(documents) != 1:
            detail = "document-absent" if not documents else "documents-multiple"
            raise KeyboardFailure("control", detail)
        document = documents[0]
        if not self.visible(document):
            raise KeyboardFailure("control", "document-absent")
        try:
            headings = self.find(_TODAY)
        except KeyboardFailure:
            raise KeyboardFailure("control", "heading-owner") from None
        if original_heading is None:
            raise KeyboardFailure("control", heading_failure)
        if len(headings) != 1:
            raise KeyboardFailure("control", "heading-owner")
        if self.binding(headings[0]) != original_heading:
            raise KeyboardFailure("control", "heading-changed")
        if not _descends(headings[0]["path"], document["path"]) or not _descends(action["path"], document["path"]):
            raise KeyboardFailure("control", "owner-ancestry")
        action_failures = []
        binding = self.binding(action, action_failures.append)
        if binding is None:
            detail = action_failures[0] if action_failures else "action-owner"
            raise KeyboardFailure("control", "action-owner" if detail == "owner-binding" else detail)
        return document, binding

    def unfocused_entry(self, document: AccessibleRow) -> tuple[tuple[int, ...], ...]:
        failures = []
        chain = self._chain(document, failures.append)
        if chain is None:
            raise KeyboardFailure("control", failures[0])
        if "ACTIVE" not in chain[0]["states"]:
            raise KeyboardFailure("control", "root-inactive")
        if not self.owns_focus(document) or "FOCUSED" in document["states"]:
            raise KeyboardFailure("control", "focus-competing")
        for row in chain:
            if "EDITABLE" in row["states"]:
                raise KeyboardFailure("control", "owner-editable")
            if "DEFUNCT" in row["states"] or not self.visible(row):
                raise KeyboardFailure("control", "owner-hidden")
        return tuple(sorted(row["path"] for row in self.rows.values() if "FOCUSED" in row["states"]))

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

    def _inside_article(self, path: tuple[int, ...], article: tuple[int, ...]) -> bool:
        return _descends(path, article) and not any(
            _role(ancestor, "article")
            for depth in range(len(article) + 1, len(path))
            if (ancestor := self.rows.get(path[:depth])) is not None
        )

    def _match(self, row: AccessibleRow, target: Target, unavailable: Callable[[], None] | None = None) -> bool:
        if not _role(row, target.role) or not self.visible(row):
            return False
        if target.own_title:
            assert target.anchor is not None
            headings = self.find(target.anchor, row["path"])
            if len(headings) != 1 or not self._inside_article(headings[0]["path"], row["path"]):
                return False
            if row.get("label_path", headings[0]["path"]) != headings[0]["path"]:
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
        if target.anchor is not None and not target.own_title:
            return len(self.find(target.anchor, row["path"])) == 1
        return True

    def find(
        self, target: Target, scope: tuple[int, ...] | None = None, *,
        unavailable: Callable[[], None] | None = None,
    ) -> list[AccessibleRow]:
        article = None
        for owner in target.within:
            owners = self.find(owner, scope, unavailable=unavailable if owner.own_title else None)
            if not owners:
                raise _OwnerUnavailable()
            if len(owners) != 1:
                raise KeyboardFailure("scope", "ambiguous")
            scope = owners[0]["path"]
            if owner.own_title:
                article = scope
        candidates = [
            row for path, row in self.rows.items()
            if (scope is None or _descends(path, scope))
            and (article is None or self._inside_article(path, article))
            and self._match(row, target, unavailable)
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

    def missing_result(self, target: Target) -> str:
        # Classify only the completed frame already used for the row lookup.
        assert target.result_context is not None
        search, terminal = target.result_context
        heading = Target(target.role, target.name)
        if self.find(heading):
            return "article-owner"
        searches = self.find(search)
        pages = self.find(Target("heading", "Page 1 result"))
        outcomes = self.find(terminal)
        if len(searches) == len(pages) == len(outcomes) == 1:
            if searches[0]["path"][:-1] == pages[0]["path"][:-1] == outcomes[0]["path"][:-1]:
                return "non-page"
        return "title-missing"

    def value(self, row: AccessibleRow, target: Target) -> str:
        value = self._value(row, target)
        if value is None:
            raise KeyboardFailure("observation", "unavailable")
        return value


@dataclass(frozen=True)
class _Reached:
    row: AccessibleRow
    path: tuple[object, ...]
    startup_binding: tuple | None
    deadline: float | None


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
        self._first_action = True
        self._today_read = False
        self._today_binding: tuple | None = None
        self._today_failure = "heading-owner"

    def _frame(self) -> _Frame:
        return _Frame(self._driver.snapshot())

    def _observed(
        self, target: Target, *, passive: bool = False, deadline: float | None = None,
    ) -> tuple[_Frame, AccessibleRow]:
        if deadline is None:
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
            if value_unavailable:
                detail = "unavailable"
            elif target.result_context is not None:
                detail = frame.missing_result(target)
            else:
                detail = "no-match"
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
        value = frame.value(row, target)
        if self._first_action and not self._today_read and not require_focus and target == _TODAY:
            self._today_read = True
            failures = []
            self._today_binding = frame.binding(row, failures.append)
            if failures:
                self._today_failure = failures[0]
        return value

    def assert_absent(self, target: Target) -> None:
        if self._frame().find(target):
            raise KeyboardFailure("observation", "present")

    @staticmethod
    def _check_reach_time(deadline: float | None) -> None:
        if deadline is not None and monotonic() >= deadline:
            raise NativeReadFailure("native-limit")

    def _reach(self, target: Target, *, first_today: bool = False) -> _Reached:
        startup = first_today and self._first_action and self._today_read
        self._first_action = False
        deadline = monotonic() + self._observation_timeout if startup else None
        frame, row = self._observed(target, deadline=deadline)
        seen = []
        binding = None
        original_frame = frame.rows.get(())
        original_identity = original_frame["identity"] if original_frame is not None else None

        def refuse(detail: str):
            raise KeyboardFailure("control", detail if startup else "reach")

        for step in range(self._tab_limit + 1):
            enter_from_client = False
            root = frame.rows.get(())
            if root is None or root["identity"] != original_identity:
                refuse("target-changed")
            focused = frame.focused_leaf()
            if step == 0 and focused is not None:
                # The conventional focused route keeps its existing traversal budget.
                deadline = None
            self._check_reach_time(deadline)
            if binding is not None:
                if frame.binding(row) != binding:
                    refuse("owner-changed")
                document, _ = frame.today_document(row, self._today_binding, self._today_failure)
                if (
                    focused is None or "EDITABLE" in focused["states"]
                    or not _descends(focused["path"], document["path"])
                ):
                    refuse("focus-lost")
                if focused is not row and (
                    not any(
                        frame.find(Target("button", name), document["path"]) == [focused]
                        for name in ("Today", "Settings")
                    )
                    or not self._ready(focused, focused)
                ):
                    refuse("target-unusable")
            if focused is None and startup and step == 0:
                document, binding = frame.today_document(row, self._today_binding, self._today_failure)
                if not frame.owns_focus(document):
                    refuse("focus-competing")
                if "EDITABLE" in document["states"]:
                    refuse("owner-editable")
                if "FOCUSED" not in document["states"]:
                    if step == self._tab_limit:
                        refuse("tab-limit")
                    before = frame.unfocused_entry(document)
                    owner = getattr(self._driver, "keyboard_owner", None)
                    if owner is None:
                        refuse("document-absent")
                    if not owner():
                        refuse("keyboard-owner")
                    self._check_reach_time(deadline)
                    frame = self._frame()
                    self._check_reach_time(deadline)
                    matches = frame.find(target)
                    if len(matches) != 1 or frame.binding(matches[0]) != binding:
                        refuse("owner-changed")
                    row = matches[0]
                    document, _ = frame.today_document(row, self._today_binding, self._today_failure)
                    if frame.unfocused_entry(document) != before:
                        refuse("owner-changed")
                    enter_from_client = True
            elif focused is None:
                refuse("focus-lost")
            else:
                if focused["identity"] in seen:
                    refuse("focus-repeat")
                if self._ready(focused, row):
                    self._check_reach_time(deadline)
                    return _Reached(row, frame.focus_path(row), binding, deadline)
                if startup and focused is row:
                    refuse("target-unusable")
                seen.append(focused["identity"])

            if step == self._tab_limit:
                refuse("tab-limit")
            self._check_reach_time(deadline)
            if enter_from_client:
                self._driver.keyboard_entry_tab(lambda: self._check_reach_time(deadline))
            else:
                self._driver.key("Tab")
            sleep(_POLL_INTERVAL)
            self._check_reach_time(deadline)
            frame = self._frame()
            self._check_reach_time(deadline)
            try:
                matches = frame.find(target)
            except KeyboardFailure as error:
                if startup:
                    refuse("target-changed")
                raise KeyboardFailure(error.reason, "reach") from None
            if len(matches) != 1 or matches[0]["identity"] != row["identity"] or matches[0]["path"] != row["path"]:
                refuse("target-changed")
            row = matches[0]
        raise KeyboardFailure("control", "reach")

    def _recheck(self, target: Target, original: _Reached) -> AccessibleRow:
        frame = self._frame()
        try:
            matches = frame.find(target)
        except KeyboardFailure as error:
            raise KeyboardFailure(error.reason, "recheck") from None
        if len(matches) != 1:
            raise KeyboardFailure("control", "recheck")
        row = matches[0]
        if (
            row["path"] != original.row["path"] or row["identity"] != original.row["identity"]
            or not self._ready(frame.focused_leaf(), row) or frame.focus_path(row) != original.path
        ):
            raise KeyboardFailure("control", "recheck")
        if original.startup_binding is not None:
            if frame.binding(row) != original.startup_binding:
                raise KeyboardFailure("control", "owner-changed")
            frame.today_document(row, self._today_binding, self._today_failure)
        self._check_reach_time(original.deadline)
        return row

    def activate(
        self, target: Target, *, scope_guard: Callable[[], None] | None = None,
        confirm: bool = False, first_today: bool = False,
    ) -> None:
        if target.role != "button":
            raise JourneyFailure("control")
        row = self._reach(target, first_today=first_today)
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
        if ("CHECKED" in row.row["states"]) == checked:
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
