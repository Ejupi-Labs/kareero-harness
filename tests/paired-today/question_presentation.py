"""Observe the native question before comparing either complete offer."""

from contextlib import contextmanager
import time

from installed_firefox_popup import native_menu_tree, popup_event_loop
from installed_inbox_check import CheckFailure, require


PREFIX = "firefox-permission-request-presentation-"
CONTENT_EVENTS = ("object:property-change:accessible-name", "object:text-changed:insert", "object:text-changed:delete")
EVENTS = (
    "object:children-changed:add", "object:children-changed:remove",
    "object:state-changed:showing", "object:state-changed:visible",
    "object:state-changed:selected", "object:bounds-changed", "window:deactivate",
    *CONTENT_EVENTS,
)
# A single fixed interval. Its second half must be quiet, even if the
# initial layout takes longer. No event can move either boundary.
SETTLE = 0.5
LIMIT = 512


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
        try:
            self.events += 1
            require(self.events <= LIMIT and event.type in EVENTS, PREFIX + "signal")
            self.record(event)
        except CheckFailure as failed:
            self.failure = failed.reason
        except Exception:
            self.failure = PREFIX + "signal"

    def record(self, event):
        kind, source = event.type, event.source
        require(isinstance(source, self.accessible) and source.get_application() == self.registration,
                PREFIX + "signal")
        if kind == "window:deactivate":
            raise CheckFailure(PREFIX + "context")
        if kind == "object:state-changed:selected":
            if source.path == self.tab[0] or source.get_role_name() == "page tab":
                raise CheckFailure(PREFIX + "context")
            return
        added = kind == "object:children-changed:add"
        removed = kind == "object:children-changed:remove"
        node = event.any_data if added or removed else source
        if isinstance(node, self.value):
            node = node.get_value()
        require(isinstance(node, self.accessible), PREFIX + "signal")
        hidden = kind in ("object:state-changed:showing", "object:state-changed:visible") and event.detail1 != 1
        changed = removed or kind in CONTENT_EVENTS or (hidden and source != self.root)
        if self.root is not None and changed and self.in_question(source):
            raise CheckFailure(PREFIX + "changed")
        if removed or hidden:
            require(not self.lineage or node.path not in self.lineage, PREFIX + "departed")
            require(node.get_role_name() != "notification", PREFIX + "departed")
            return
        positive = added or kind in ("object:state-changed:showing", "object:state-changed:visible")
        witness = None
        if positive and self.empty and self.presented is None and node.get_role_name() != "notification":
            parent = node.get_parent()
            if parent is not None and parent.get_role_name() == "notification":
                require((parent.path, parent.get_process_id()) == self.empty and (not added or source == parent),
                        PREFIX + "identity")
                witness, node = node, parent
        if node.get_role_name() != "notification":
            # Never collect names or other content. Movement on any native
            # descendant of the question counts during the quiet interval.
            if self.root is not None and self.in_question(node):
                self.movement()
            return
        require(self.armed, PREFIX + "stale")
        require(kind not in CONTENT_EVENTS, PREFIX + "changed")
        require(node.get_application() == self.registration and node.get_process_id() == self.pid
                and isinstance(node.path, str) and node.path.startswith("/"), PREFIX + "identity")
        require(self.root is None or (self.root == node and self.lineage[0] == node.path
                                     and (not added or witness is not None)),
                PREFIX + "identity")
        lineage = self.parents(node)
        require(not self.lineage or self.lineage == lineage, PREFIX + "identity")
        self.root, self.lineage = node, lineage
        if self.presented is None:
            # Bounds alone cannot distinguish an already visible empty
            # container from its new question. Bind the first visible direct
            # child to that exact container and both subsequent observations.
            if positive and visible(node):
                if (node.path, self.pid) == self.empty:
                    if witness is None or not visible(witness):
                        return
                    require(self.parents(witness) == (witness.path, *lineage), PREFIX + "identity")
                    self.child = witness, (witness.path, self.pid, witness.get_role_name())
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
        raise CheckFailure(PREFIX + "signal")

    def parents(self, node):
        paths = []
        for _ in range(56):
            require(node is not None and isinstance(node.path, str) and node.path.startswith("/")
                    and node.get_application() == self.registration
                    and node.get_process_id() == self.pid and node.path not in paths, PREFIX + "identity")
            paths.append(node.path)
            if node.path == self.frame[1]:
                require(node.get_role_name() == "frame", PREFIX + "identity")
                return tuple(paths)
            node = node.get_parent()
        raise CheckFailure(PREFIX + "identity")

    def movement(self):
        require(self.presented is None or time.monotonic() < self.presented + SETTLE / 2, PREFIX + "movement")

    def drain(self, deadline):
        for _ in range(LIMIT):
            require(time.monotonic() < deadline, PREFIX + "timeout")
            try:
                more = self.loop.iteration(False)
            except Exception:
                raise CheckFailure(PREFIX + "signal") from None
            if self.failure:
                raise CheckFailure(self.failure)
            require(type(more) is bool, PREFIX + "signal")
            if not more:
                require(time.monotonic() < deadline, PREFIX + "timeout")
                return
        raise CheckFailure(PREFIX + "signal")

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
        path = offer.notification[0]
        branch = [(address, owner, role, shown) for index, (address, owner, role), shown in tree.nodes
                  if path[:len(index)] == index]
        require(tuple(address for address, *_ in reversed(branch)) == self.lineage
                and all(owner == self.pid for _, owner, _, _ in branch)
                and branch[-1][2:] == ("notification", True), PREFIX + "identity")
        if self.child:
            require(any(index[:-1] == path and identity == self.child[1] and shown
                        for index, identity, shown in tree.nodes), PREFIX + "identity")
