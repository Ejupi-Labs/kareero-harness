"""Observe the native question before comparing either complete offer."""

from contextlib import contextmanager
import re
import time

from pyatspi.appevent import EventType

from installed_firefox_popup import native_menu_tree, popup_event_loop
from installed_inbox_check import CheckFailure, PRESENTATION_CAUSES, SETTLING_NULL_ADDITIONS, require


PREFIX = "firefox-permission-request-presentation-"
CONTENT_EVENTS = ("object:property-change:accessible-name", "object:text-changed:insert", "object:text-changed:delete")
EVENTS = (
    "object:children-changed:add", "object:children-changed:remove",
    "object:state-changed:showing", "object:state-changed:visible",
    "object:state-changed:selected", "object:bounds-changed", "window:deactivate",
    *CONTENT_EVENTS,
)
SYSTEM_EVENTS = {
    kind + ":system": kind for kind in (
        "object:children-changed:add", "object:children-changed:remove",
        "object:text-changed:insert", "object:text-changed:delete",
    )
}
# A single fixed interval. Its second half must be quiet, even if the
# initial layout takes longer. No event can move either boundary.
SETTLE = 0.5
LIMIT = 512


def event_kind(raw):
    return classify(raw)[0]


def classify(raw):
    if type(raw) is EventType:
        # The binding parses stripped components. Only its original string is evidence.
        raw = str.__str__(raw)
    require(type(raw) is str and 0 < len(raw) <= 128, PREFIX + "kind-invalid")
    kind = SYSTEM_EVENTS.get(raw, raw)
    if kind in EVENTS:
        return kind, kind != raw
    # These distinctions describe a refusal only. Never trim a detail to
    # make a signal eligible or subscribe twice to the same transition.
    if raw.endswith(":"):
        raise CheckFailure(PREFIX + "kind-empty")
    if raw.endswith(":system"):
        raise CheckFailure(PREFIX + "kind-system")
    raise CheckFailure(PREFIX + "kind")


def visible(node):
    from gi.repository import Atspi
    states = node.get_state_set()
    return (states.contains(Atspi.StateType.SHOWING) and states.contains(Atspi.StateType.VISIBLE)
            and not states.contains(Atspi.StateType.DEFUNCT))


class QuestionPresentation:
    def __init__(self, browser):
        self.browser = browser
        self.context, blank = browser.preopen_notification
        self.empty = blank.identity[1:] if blank is not None else None
        self.child = None
        self.popup_departed = False
        self.unconfirmed = None
        self.registration, _, self.frame, _ = self.context
        self.tab = browser.preopen_tree.selected
        self.pid = browser.process.pid
        self.armed = False
        self.root = self.lineage = self.presented = self.failure = None
        self.events = 0
        self.request_deadline = 0

    @contextmanager
    def listen(self):
        attempted = []
        completed = False
        try:
            try:
                self.loop, _, create, self.accessible, self.value = popup_event_loop()
                listener = create(self.observe, None)
                for kind in EVENTS:
                    attempted.append(kind)
                    require(listener.register_with_app(kind, None, self.registration), PREFIX + "registration")
            except Exception:
                raise CheckFailure(PREFIX + "registration") from None
            yield
            completed = True
        finally:
            for kind in attempted:
                try:
                    if listener.deregister(kind):
                        continue
                except Exception:
                    pass
                self.browser.question_cleanup_failed = True
            self.armed = False
            # Preserve a first refusal. The browser retirement check also
            # reports listener cleanup independently on the failed path.
            if completed:
                if self.failure:
                    raise CheckFailure(self.failure)
                require(not self.browser.question_cleanup_failed, PREFIX + "cleanup")

    def observe(self, event, _):
        if self.failure:
            return
        phase = "before" if not self.armed else "await" if self.presented is None else "settle"
        self.cause = "unknown"
        try:
            self.events += 1
            require(self.events <= LIMIT, PREFIX + "limit")
            self.cause = "kind-invalid"
            self.record(event, *classify(event.type))
            return
        except CheckFailure as failed:
            self.cause = failed.reason.removeprefix(PREFIX) if isinstance(failed.reason, str) else "unknown"
        except Exception:
            pass
        recognized = self.cause in PRESENTATION_CAUSES or (phase == "settle" and self.cause in SETTLING_NULL_ADDITIONS)
        cause = self.cause if recognized else "unknown"
        self.failure = self.failure or PREFIX + phase + "-" + cause

    def departing_popup(self, source, node, position):
        # The held tree includes the reviewed document boundary, never its
        # web contents. Only that exact edge may retire without a role query.
        held = self.browser.preopen_popup
        if not held or node.path != held[2][1]:
            return False
        surface, tree, (path, address, pid) = held
        reason = PREFIX + "removal"
        require(self.armed and not self.popup_departed and surface[0] == self.context
                and pid == self.pid and node.get_process_id() == pid and node.get_application() == self.registration
                and type(position) is int and position == path[-1]
                and address not in (self.tab[0], self.frame[1], self.empty and self.empty[0])
                and address not in (self.lineage or ()) and address != self.unconfirmed
                and (not self.child or self.child[1][0] != address), reason)
        branch = [(identity, shown) for index, identity, shown in tree.nodes if path[:len(index)] == index]
        require(len(branch) >= 2 and branch[-1] == ((address, pid, "document web"), True)
                and all(owner == pid and role != "notification" for (key, owner, role), _ in branch)
                and branch[-2][0] == (source.path, pid, source.get_role_name())
                and self.parents(source) == tuple(key for (key, _, _), _ in reversed(branch[:-1])), reason)
        self.popup_departed = True
        return True

    def addition_owner(self, source):
        # The registration was already verified. Only use the binding's local path
        # and held objects, even when the child that caused the event is gone.
        try:
            path = source.path
            if (type(path) is not str or not re.fullmatch(r"(/[A-Za-z0-9_]+)+", path)
                    or path == "/org/a11y/atspi/null" or not self.lineage):
                return "unknown"
            root = source == self.root
            if root or path == self.lineage[0]:
                return "root" if root and path == self.lineage[0] else "unknown"
            if self.child:
                child = source == self.child[0]
                if child or path == self.child[1][0]:
                    return "child" if child and path == self.child[1][0] else "unknown"
            return "ancestor" if path in self.lineage[1:] else "other"
        except Exception:
            return "unknown"

    def record(self, event, kind, system):
        self.cause = "source"
        source = event.source
        require(isinstance(source, self.accessible) and source.get_application() == self.registration,
                PREFIX + "source")
        if kind == "window:deactivate":
            raise CheckFailure(PREFIX + "context")
        if kind == "object:state-changed:selected":
            self.cause = "role"
            if source.path == self.tab[0] or source.get_role_name() == "page tab":
                raise CheckFailure(PREFIX + "context")
            return
        added = kind == "object:children-changed:add"
        removed = kind == "object:children-changed:remove"
        node = source
        if added or removed:
            change = "add" if added else "remove"
            self.cause = change + "-read"
            node = event.any_data
            wrapped = isinstance(node, self.value)
            if wrapped:
                self.cause = change + "-unwrap"
                node = node.get_value()
            self.cause = change + "-type"
            if added and node is None and self.presented is not None:
                payload, detail = ("w" if wrapped else "d"), ("s" if system else "e")
                raise CheckFailure(PREFIX + f"add-{payload}-{detail}-{self.addition_owner(source)}")
            require(node is not None, PREFIX + change + "-absent")
            require(isinstance(node, self.accessible), PREFIX + self.cause)
        hidden = False
        if kind in ("object:state-changed:showing", "object:state-changed:visible"):
            self.cause = "showing-read" if kind == "object:state-changed:showing" else "visible-read"
            hidden = event.detail1 != 1
        changed = removed or kind in CONTENT_EVENTS or (hidden and source != self.root)
        self.cause = "parent"
        if self.root is not None and changed and self.in_question(source):
            raise CheckFailure(PREFIX + "changed")
        if removed or hidden:
            self.cause = "removal"
            if removed and self.departing_popup(source, node, event.detail1):
                return
            require(not self.lineage or node.path not in self.lineage, PREFIX + "departed")
            role = node.get_role_name()
            require(role and role not in ("invalid", "unknown"), PREFIX + "removal")
            require(role != "notification", PREFIX + "departed")
            return
        positive = added or kind in ("object:state-changed:showing", "object:state-changed:visible")
        witness = None
        self.cause = "role"
        # A competing branch can appear only through its child and vanish
        # before either snapshot. Only the first witness starts the clock.
        if added and source.get_role_name() == "notification":
            # A detached or reparented payload cannot erase its event source.
            self.cause = "parent"
            require(node.get_parent() == source, PREFIX + "parent")
            require(node.get_role_name() != "notification", PREFIX + "parent")
            witness, node = node, source
        elif positive and node.get_role_name() != "notification":
            self.cause = "parent"
            parent = node.get_parent()
            if parent is not None and parent.get_role_name() == "notification":
                require(not added or source == parent, PREFIX + "parent")
                witness, node = node, parent
        self.cause = "role"
        if node.get_role_name() != "notification":
            # Never collect names or other content. Movement on any native
            # descendant of the question counts during the quiet interval.
            self.cause = "parent"
            if self.root is not None and self.in_question(node):
                self.movement()
            return
        require(self.armed, PREFIX + "stale")
        require(kind not in CONTENT_EVENTS, PREFIX + "changed")
        self.cause = "identity"
        require(node.get_application() == self.registration and node.get_process_id() == self.pid
                and isinstance(node.path, str) and node.path.startswith("/"), PREFIX + "identity")
        original = (node.path, self.pid) == self.empty
        if original and self.root is None and witness is None:
            # The existing empty notification may move before a sibling
            # appears. It is not a candidate until it has a new child.
            return
        require(self.unconfirmed is None or self.unconfirmed == node.path, PREFIX + "identity")
        if not positive and self.root is None:
            # Remember competing bounds only to refuse a second branch.
            self.unconfirmed = node.path
            return
        self.cause = "parent"
        if added and witness is None:
            require(node.get_parent() == source, PREFIX + "parent")
        require(self.root is None or (self.root == node and self.lineage[0] == node.path
                                     and (not added or witness is not None)),
                PREFIX + "identity")
        self.cause = "parent"
        lineage = self.parents(node)
        if self.popup_departed:
            address = self.browser.preopen_popup[2][1]
            require(address not in lineage and (witness is None or witness.path != address), PREFIX + "identity")
        require(not self.lineage or self.lineage == lineage, PREFIX + "identity")
        self.root, self.lineage = node, lineage
        if self.presented is None:
            self.cause = "state"
            require(positive and visible(node), PREFIX + "state")
            if witness is not None:
                require(visible(witness), PREFIX + "state")
                self.cause = "parent"
                require(self.parents(witness) == (witness.path, *lineage), PREFIX + "parent")
                self.cause = "role"
                role = witness.get_role_name()
                require(role and role not in ("invalid", "unknown"), PREFIX + "role")
                self.child = witness, (witness.path, self.pid, role)
            self.presented = time.monotonic()
        else:
            self.movement()

    def in_question(self, node):
        for _ in range(56):
            if node is None or node == self.registration:
                return False
            if node == self.root:
                return True
            node = node.get_parent()
        raise CheckFailure(PREFIX + "parent")

    def parents(self, node):
        paths = []
        for _ in range(56):
            require(node is not None and isinstance(node.path, str) and node.path.startswith("/")
                    and node.get_application() == self.registration
                    and node.get_process_id() == self.pid and node.path not in paths
                    and node.get_role_name() != "document web", PREFIX + "parent")
            paths.append(node.path)
            if node.path == self.frame[1]:
                require(node.get_role_name() == "frame", PREFIX + "parent")
                return tuple(paths)
            node = node.get_parent()
        raise CheckFailure(PREFIX + "parent")

    def movement(self):
        require(self.presented is None or time.monotonic() < self.presented + SETTLE / 2, PREFIX + "movement")

    def drain(self, deadline):
        for _ in range(LIMIT):
            require(time.monotonic() < deadline, PREFIX + "timeout")
            try:
                more = self.loop.iteration(False)
            except Exception:
                raise CheckFailure(self.failure or PREFIX + "iteration") from None
            if self.failure:
                raise CheckFailure(self.failure)
            require(type(more) is bool, PREFIX + "pump")
            if not more:
                require(time.monotonic() < deadline, PREFIX + "timeout")
                return
        raise CheckFailure(PREFIX + "drain")

    def arm(self):
        require(not self.armed and self.browser.permission_context == self.context, PREFIX + "context")
        self.drain(self.request_deadline)
        self.armed = True

    def wait(self, deadline):
        while True:
            self.drain(deadline)
            if self.presented is not None and time.monotonic() >= self.presented + SETTLE:
                self.check(deadline)
                return
            time.sleep(min(0.02, max(0, deadline - time.monotonic())))

    def check(self, deadline):
        self.browser.preopen_focus(PREFIX + "context")
        self.drain(deadline)
        try:
            require(self.armed and self.presented is not None and self.root.get_role_name() == "notification"
                    and visible(self.root)
                    and self.parents(self.root) == self.lineage, PREFIX + "identity")
            if self.child:
                node, identity = self.child
                require(visible(node) and (node.path, node.get_process_id(), node.get_role_name()) == identity
                        and node.get_parent() == self.root and self.parents(node) == (node.path, *self.lineage),
                        PREFIX + "identity")
        except Exception:
            raise CheckFailure(PREFIX + "identity") from None
        self.drain(deadline)

    def bind(self, rows, offer):
        require(offer.context == self.context and offer.notification[1:] == (self.lineage[0], self.pid),
                PREFIX + "identity")
        tree = native_menu_tree(rows, self.context, self.pid, PREFIX + "context")
        require(tree.selected == self.tab, PREFIX + "context")
        if self.popup_departed:
            require(all(identity[0] != self.browser.preopen_popup[2][1] for _, identity, _ in tree.nodes),
                    PREFIX + "identity")
        if self.empty and offer.notification[1:] != self.empty:
            # The original classifier has already checked the complete empty
            # surface, its allowed topology change and the separate question.
            require(offer.pair is not None and offer.pair.empty.identity[1:] == self.empty
                    and offer.pair.tree == tree, PREFIX + "identity")
        else:
            require(offer.pair is None, PREFIX + "identity")
        path = offer.notification[0]
        branch = [(address, owner, role, shown) for index, (address, owner, role), shown in tree.nodes
                  if path[:len(index)] == index]
        require(tuple(address for address, *_ in reversed(branch)) == self.lineage
                and all(owner == self.pid for _, owner, _, _ in branch)
                and branch[-1][2:] == ("notification", True), PREFIX + "identity")
        if self.child:
            require(any(index[:-1] == path and identity == self.child[1] and shown
                        for index, identity, shown in tree.nodes), PREFIX + "identity")
