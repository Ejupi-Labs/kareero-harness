"""Validate WebKit's single embedded scroll pane without traversing a second tree."""


def require(condition):
    if not condition:
        raise ValueError("reader-tree")


class WebKitBridge:
    """One observation, within an already process-checked forward traversal."""

    def __init__(self, owner, at):
        self.owner = owner
        self.at = at
        self.edge = None

    def observe(self, pane, forward, returned, position):
        require(self.edge is None and position == 0 and returned is not None and forward is not None)
        require(pane.getRoleName() == "scroll pane" and forward.getRoleName() == "filler")
        host = forward.get_parent()
        require(host is not None and host not in (forward, returned, pane))
        require(pane not in (forward, returned) and forward != returned)
        self.edge = (host, forward, returned, pane)
        self.initial = self._inspect()

    def verify(self, visited):
        if self.edge is None:
            return
        host, forward, returned, pane = self.edge
        require(host in visited and forward in visited and pane in visited and returned not in visited)
        require(self._inspect() == self.initial)

    def _inspect(self):
        host, forward, returned, pane = self.edge
        # The host, forward filler and pane already belong to the caller's
        # checked traversal. Never refresh an unowned return handle.
        process = pane.get_process_id()
        require(process > 1 and process != self.owner and host.get_process_id() == self.owner)
        for handle in (forward, returned):
            require(handle.get_process_id() == process)
        for obj in self.edge:
            obj.clear_cache()

        require(host.getRoleName() == "filler" and host.get_process_id() == self.owner)
        require(host.childCount == 1 and host.getChildAtIndex(0) == forward)
        require(pane.getRoleName() == "scroll pane" and pane.get_process_id() == process)
        require(pane.get_index_in_parent() == 0 and pane.get_parent() == returned)
        application = forward.get_application()
        require(application is not None)
        visibility = []
        for handle in (forward, returned):
            require(handle.getRoleName() == "filler" and handle.get_process_id() == process)
            require(handle.get_application() == application and handle.get_parent() == host)
            require(handle.get_index_in_parent() == 0 and handle.childCount == 1)
            require(handle.getChildAtIndex(0) == pane)
            state = handle.getState()
            require(not any(state.contains(getattr(self.at, "STATE_" + flag)) for flag in (
                "ACTIVE", "DEFUNCT", "EDITABLE", "FOCUSED", "FOCUSABLE", "ENABLED", "SENSITIVE")))
            visibility.append((state.contains(self.at.STATE_VISIBLE), state.contains(self.at.STATE_SHOWING)))
        require(visibility[0] == visibility[1])
        return process, application, visibility
