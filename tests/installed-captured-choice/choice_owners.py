"""Independently bind restored Agent history to its native indexed list."""

from contextlib import contextmanager
import json
from pathlib import Path
import re
import subprocess
import sys
import time


OWNER_READ = 'choice-packet-history-owner-read'
OWNER_BINDING = 'choice-packet-history-owner-binding'
OWNER_CHANGED = 'choice-packet-history-owner-changed'
OWNER_WINDOW = 'choice-packet-history-owner-window'
OWNER_START = 'choice-packet-history-owner-start'
OWNER_DEADLINE = 'choice-packet-history-owner-deadline'
OWNER_ENVELOPE = 'choice-packet-history-owner-envelope'
OWNER_IMPORT = 'choice-packet-history-owner-import'
OWNER_ROOTS = 'choice-packet-history-owner-roots'
OWNER_DESCENDANT = 'choice-packet-history-owner-descendant'
OWNER_IDENTITY = 'choice-packet-history-owner-identity'
OWNER_TRAVERSAL = 'choice-packet-history-owner-traversal'
OWNER_CHILD = 'choice-packet-history-owner-child'
OWNER_TEXT = 'choice-packet-history-owner-text'
OWNER_STATE = 'choice-packet-history-owner-state'
OWNER_GEOMETRY = 'choice-packet-history-owner-geometry'
OWNER_FINAL = 'choice-packet-history-owner-final'
OWNER_BRIDGE = 'choice-packet-history-owner-bridge'
OWNER_FAILURES = frozenset({
    OWNER_READ, OWNER_BINDING, OWNER_CHANGED, OWNER_WINDOW, OWNER_START, OWNER_DEADLINE, OWNER_ENVELOPE,
    OWNER_IMPORT, OWNER_ROOTS, OWNER_DESCENDANT, OWNER_IDENTITY, OWNER_TRAVERSAL, OWNER_CHILD,
    OWNER_TEXT, OWNER_STATE, OWNER_GEOMETRY, OWNER_FINAL, OWNER_BRIDGE,
})
MAX_NODES, MAX_DEPTH, MAX_TEXT = 2200, 55, 14000
BUTTONS = {'button', 'push button'}
LABEL_ROLES = {'label', 'paragraph', 'section-text', 'static', 'text', 'time'}
TIME = re.compile(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?(?:Z|[+-]\d\d:\d\d)', re.ASCII)
ACTIONS = ('Open saved version 2', 'Open saved version 1')
MARKER = 'Selected in Agent · Version 2'
READ_WINDOW = 15
OK = b'owners-verified\n'


class OwnerFailure(ValueError):
    """Report only a closed refusal, never the underlying native error."""

    def __init__(self, reason=OWNER_BINDING):
        self.reason = reason if reason in OWNER_FAILURES else OWNER_READ
        super().__init__(self.reason)


def require(condition, reason=OWNER_BINDING):
    if not condition:
        raise OwnerFailure(reason)


@contextmanager
def operation(reason):
    try:
        yield
    except OwnerFailure:
        raise
    except Exception:
        raise OwnerFailure(reason) from None


def check_times(times, reason=OWNER_BINDING):
    require(type(times) in (list, tuple) and len(times) == 2 and
            all(type(when) is str and TIME.fullmatch(when) for when in times) and times[0] != times[1],
            reason)


def normalized(value, reason=OWNER_BINDING):
    require(type(value) is str and len(value) <= MAX_TEXT, reason)
    return ' '.join(value.split())


def projections(row):
    return {value for value in (normalized(row['name']), normalized(row['text'])) if value}


def indexed_rows(rows):
    require(isinstance(rows, (tuple, list)) and 1 <= len(rows) <= MAX_NODES)
    indexed, identities, next_slot = {}, set(), {}
    previous = None
    for row in rows:
        require(type(row) is dict and type(row.get('name')) is str and type(row.get('text')) is str)
        path = row.get('path')
        identity = row.get('identity')
        require(type(path) is tuple and 1 <= len(path) <= MAX_DEPTH + 1 and
                all(type(slot) is int and 0 <= slot < MAX_NODES for slot in path) and
                (type(identity) is str and 0 < len(identity) <= MAX_TEXT or
                 type(identity) is tuple and len(identity) == 2 and
                 all(type(value) is str and 0 < len(value) <= MAX_TEXT for value in identity)) and
                identity not in identities and (previous is None or path > previous))
        require(type(row.get('role')) is str and isinstance(row.get('states'), (set, frozenset)) and
                'DEFUNCT' not in row['states'])
        if previous is not None:
            parent = path[:-1]
            require(parent in indexed and path[-1] == next_slot.get(parent, 0))
            next_slot[parent] = path[-1] + 1
        indexed[path] = row
        identities.add(identity)
        previous = path
    return indexed


def inside(path, owner):
    return len(path) > len(owner) and path[:len(owner)] == owner


def rectangle(row, reason=OWNER_BINDING):
    rect = row.get('rect')
    require(type(rect) in (tuple, list) and len(rect) == 4 and
            all(type(value) is int and -100000 <= value <= 100000 for value in rect) and
            rect[2] > 0 and rect[3] > 0, reason)
    return tuple(rect)


def agreeing_labels(carriers, geometry_reason=OWNER_BINDING):
    require(1 <= len(carriers) <= 2)
    first, *rest = carriers
    rect = rectangle(first, geometry_reason)
    for carrier in rest:
        require(rectangle(carrier, geometry_reason) == rect and carrier['role'] != first['role'])


def prove_owners(rows, times, *, geometry_reason=OWNER_BINDING):
    """Return a private identity and projection pin for both exact saved rows."""
    check_times(times)
    indexed = indexed_rows(rows)
    buttons = []
    items = []
    for name in ACTIONS:
        matched = [path for path, row in indexed.items() if row['name'] == name]
        require(len(matched) == 1)
        button = matched[0]
        row = indexed[button]
        require(row['role'] in BUTTONS and {'VISIBLE', 'ENABLED', 'SENSITIVE'} <= row['states'] and
                not {'EDITABLE', 'BUSY'} & row['states'])
        ancestors = [button[:depth] for depth in range(1, len(button))
                     if indexed[button[:depth]]['role'] == 'list item']
        require(len(ancestors) == 1)
        buttons.append(button)
        items.append(ancestors[0])
    latest, earlier = items
    require(latest < earlier and latest[:-1] == earlier[:-1] and bool(latest[:-1]))
    common = latest[:-1]
    require(indexed[common]['role'] == 'list' and 'VISIBLE' in indexed[common]['states'] and
            tuple(path for path in indexed if path[:-1] == common) == (latest, earlier))
    require(all('VISIBLE' in indexed[item]['states'] and not {'EDITABLE', 'BUSY'} & indexed[item]['states']
                for item in (*items, common)))

    selected_paths = []
    for index, (item, button, when) in enumerate(zip(items, buttons, times)):
        prefix = ('Latest' if index == 0 else 'Saved') + ' ·'
        date = prefix + ' ' + when
        dates, bare_times, prefixes, markers = [], [], [], []
        for path, row in indexed.items():
            if path != item and not inside(path, item):
                continue
            if path == button:
                continue
            values = projections(row)
            if not values:
                continue
            marker_text = any('Selected in' in value or value == 'Selected' for value in values)
            if marker_text:
                require(index == 0 and 'VISIBLE' in row['states'])
                # An exact aggregate may repeat its own caption. The independent
                # paragraph below is still mandatory and must occur after the date.
                caption = {date + gap + MARKER for gap in ('', ' ')}
                if path == item:
                    allowed = caption | {lead + gap + value for value in caption for gap in ('', ' ')
                                         for lead in (ACTIONS[index], '\ufffc')}
                    require(values <= allowed | {date, when, ACTIONS[index], '\ufffc'})
                    continue
                if row['role'] in {'section', 'panel', 'grouping', 'filler'} and values & caption:
                    require(values <= caption | {date, when})
                    continue
                require(values == {MARKER} and row['role'] in LABEL_ROLES and path > button)
                markers.append(row)
                continue
            if row['role'] not in LABEL_ROLES or path <= button:
                continue
            if values & {date, when, prefix, prefix + ' \ufffc', prefix + '\ufffc'}:
                require(values <= {date, when, prefix, prefix + ' \ufffc', prefix + '\ufffc'} and
                        'VISIBLE' in row['states'])
                if date in values:
                    dates.append(row)
                elif when in values:
                    bare_times.append(row)
                else:
                    prefixes.append(path)
            elif any(TIME.search(value) or value.startswith(('Latest ·', 'Saved ·')) for value in values):
                raise OwnerFailure()
        if dates:
            agreeing_labels(dates, geometry_reason)
            require(all(any(inside(row['path'], date_row['path']) for date_row in dates)
                        for row in bare_times) or not bare_times)
            dated = dates + bare_times
        else:
            agreeing_labels(bare_times, geometry_reason)
            require(all(any(inside(row['path'], prefix_path) for prefix_path in prefixes) for row in bare_times))
            dated = bare_times
        if index == 0:
            agreeing_labels(markers, geometry_reason)
            require(any(row['role'] == 'paragraph' or row.get('tags') == ('tag:p',) for row in markers))
            require(all(max(date_row['path'] for date_row in dated) < marker['path'] for marker in markers))
        else:
            require(not markers)
        selected_paths.extend(row['path'] for row in dated + markers)

    require(not any(
        any('Selected in' in value or value == 'Selected' for value in projections(row))
        for path, row in indexed.items()
        if not any(path == item or inside(path, item) for item in items) and row['role'] in LABEL_ROLES
    ))
    ownership = tuple((path, row['identity'], row['role'], tuple(sorted(row['states'])), row['name'], row.get('bridge'))
                      for path, row in indexed.items()
                      if path == common or inside(path, common) or inside(common, path))
    facts = tuple((path, tuple(sorted(projections(indexed[path]))), rectangle(indexed[path], geometry_reason))
                  for path in selected_paths)
    return ownership, facts


def verify_samples(capture, times, active, *, geometry_reason=OWNER_BINDING):
    def observe():
        with operation(OWNER_WINDOW):
            require(active() is not False, OWNER_WINDOW)
        with operation(OWNER_READ):
            result = prove_owners(capture(), times, geometry_reason=geometry_reason)
        with operation(OWNER_WINDOW):
            require(active() is not False, OWNER_WINDOW)
        return result

    first = observe()
    require(observe() == first, OWNER_CHANGED)


def native_dependencies():
    with operation(OWNER_IMPORT):
        from installed_desktop_window import belongs, process_start
        from installed_webkit_bridge import WebKitBridge
        import pyatspi as at
    return at, belongs, process_start, WebKitBridge


def capture_native(pid, generation):
    """Read one complete owned tree. Inspect text only in the candidate history."""
    at, belongs, process_start, bridge_type = native_dependencies()
    with operation(OWNER_ROOTS):
        desktop = at.Registry.getDesktop(0)
        require(desktop is not None and process_start(pid) == generation, OWNER_ROOTS)

    def owned_roots(reason):
        with operation(reason):
            desktop.clear_cache()
            count = desktop.childCount
            require(type(count) is int and 0 <= count <= MAX_NODES, reason)
            roots = []
            for slot in range(count):
                node = desktop.getChildAtIndex(slot)
                require(node is not None, reason)
                owner = node.get_process_id()
                require(type(owner) is int and owner >= 0, reason)
                if belongs(owner, pid):
                    roots.append(((slot,), node))
            require(len(roots) == 1 and roots[0][1].get_process_id() == pid, reason)
            return count, roots[0]

    root_count, (root_path, root_node) = owned_roots(OWNER_ROOTS)
    bridge = bridge_type(pid, at)

    def identity(node, reason=OWNER_IDENTITY):
        with operation(reason):
            owner, path = node.app.bus_name, node.path
            require(type(owner) is str and re.fullmatch(r':[0-9]{1,10}\.[0-9]{1,10}', owner) is not None and
                    type(path) is str and len(path) <= 180 and re.fullmatch(r'(?:/[A-Za-z0-9_]+)+', path) is not None,
                    reason)
            return owner, path

    observed, nodes, seen = {}, {}, set()
    states = ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'DEFUNCT', 'EDITABLE', 'BUSY')
    bridge_pin = None

    def process(node, reason=OWNER_DESCENDANT):
        with operation(reason):
            owner = node.get_process_id()
            require(type(owner) is int and owner > 1, reason)
            if owner not in observed:
                require(belongs(owner, pid), reason)
                start = process_start(owner)
                require(type(start) is str and re.fullmatch(r'[0-9]{1,20}', start) is not None, reason)
                observed[owner] = start
            return owner

    def reciprocal(path, node, parent):
        nonlocal bridge_pin
        with operation(OWNER_CHILD):
            returned = node.get_parent()
            require(parent.getChildAtIndex(path[-1]) == node, OWNER_CHILD)
        if returned == parent:
            with operation(OWNER_CHILD):
                require(node.get_index_in_parent() == path[-1], OWNER_CHILD)
            return
        with operation(OWNER_BRIDGE):
            require(bridge_pin is None and path[-1] == 0 and returned is not None and
                    node.getRoleName() == 'scroll pane' and parent.getRoleName() == 'filler', OWNER_BRIDGE)
            embedded = process(node, OWNER_BRIDGE)
            require(embedded != pid and process(parent, OWNER_BRIDGE) == embedded and
                    process(returned, OWNER_BRIDGE) == embedded, OWNER_BRIDGE)
            host_path = path[:-2]
            require(host_path in nodes, OWNER_BRIDGE)
            host = nodes[host_path][0]
            require(parent.get_parent() == host and process(host, OWNER_BRIDGE) == pid, OWNER_BRIDGE)
            handles = tuple(identity(member, OWNER_BRIDGE) for member in (host, parent, returned, node))
            require(len(set(handles)) == 4 and handles[2] not in seen and handles[1][0] == handles[2][0] == handles[3][0],
                    OWNER_BRIDGE)
            bridge.observe(node, parent, returned, path[-1])
            bridge_pin = handles
            return handles

    def walk(path, node, parent=None):
        require(node is not None and len(nodes) < MAX_NODES and len(path) <= MAX_DEPTH + 1, OWNER_TRAVERSAL)
        owner = process(node)
        with operation(OWNER_TRAVERSAL):
            node.clear_cache()
        require(process(node) == owner, OWNER_DESCENDANT)
        handle = identity(node)
        require(handle not in seen and (bridge_pin is None or handle != bridge_pin[2]), OWNER_IDENTITY)
        seen.add(handle)
        with operation(OWNER_TRAVERSAL):
            role, children = node.getRoleName(), node.childCount
            require(type(role) is str and bool(role) and type(children) is int and 0 <= children <= MAX_NODES,
                    OWNER_TRAVERSAL)
        role = 'section-text' if role == 'section' and children == 0 else role
        row = dict(path=path, identity=handle, role=role, name='', text='', states=frozenset(), rect=None)
        if parent is not None:
            checked_bridge = reciprocal(path, node, parent)
            if checked_bridge is not None:
                row['bridge'] = checked_bridge
        if role in BUTTONS | {'frame', 'window'}:
            with operation(OWNER_TEXT):
                name = node.name
                row['name'] = normalized('' if name is None else name, OWNER_TEXT)
        nodes[path] = node, row, children
        for slot in range(children):
            with operation(OWNER_TRAVERSAL):
                child = node.getChildAtIndex(slot)
            walk((*path, slot), child, node)

    walk(root_path, root_node)
    candidates = [path for path, (_, row, _) in nodes.items() if row['name'] in ACTIONS]
    # Include the structural owner and its whole native subtree, even if the
    # later pure proof will reject the particular row positions or roles.
    owners = {path[:depth] for path in candidates for depth in range(1, len(path))
              if nodes[path[:depth]][1]['role'] == 'list'}
    require(len(owners) == 1, OWNER_BINDING)
    history, = owners
    frames = []
    for path, (node, row, children) in nodes.items():
        in_history = path == history or inside(path, history)
        if in_history or row['role'] in {'frame', 'window'}:
            with operation(OWNER_STATE):
                state = node.getState()
                row['states'] = frozenset(flag for flag in states if state.contains(getattr(at, 'STATE_' + flag)))
                require('DEFUNCT' not in row['states'], OWNER_STATE)
        if row['role'] in {'frame', 'window'} and {'VISIBLE', 'SHOWING'} <= row['states']:
            frames.append(path)
        if not in_history:
            continue
        with operation(OWNER_CHILD):
            require(node.childCount == children, OWNER_CHILD)
            if path != history:
                expected_parent = nodes[path[:-1]][0]
                parent = node.get_parent()
                require(parent is not None and identity(parent, OWNER_CHILD) == nodes[path[:-1]][1]['identity'] and
                        expected_parent.getChildAtIndex(path[-1]) == node and
                        node.get_index_in_parent() == path[-1], OWNER_CHILD)
        role = row['role']
        if role in LABEL_ROLES | {'list item', 'section', 'panel', 'grouping', 'filler'}:
            with operation(OWNER_TEXT):
                name = node.name
                row['name'] = normalized('' if name is None else name, OWNER_TEXT)
                interfaces = node.get_interfaces()
                require(isinstance(interfaces, (tuple, list)) and len(interfaces) <= 40 and
                        all(type(interface) is str for interface in interfaces), OWNER_TEXT)
                if set(interfaces) & {'Text', 'org.a11y.atspi.Text'}:
                    text = node.queryText()
                    length = text.characterCount
                    require(type(length) is int and 0 <= length <= MAX_TEXT, OWNER_TEXT)
                    value = text.getText(0, length) if length else ''
                    require(type(value) is str and len(value) == length, OWNER_TEXT)
                    row['text'] = normalized(value, OWNER_TEXT)
            if role in LABEL_ROLES and 'VISIBLE' in row['states'] and projections(row):
                with operation(OWNER_GEOMETRY):
                    box = node.queryComponent().getExtents(at.DESKTOP_COORDS)
                    row['rect'] = (box.x, box.y, box.width, box.height)
                    require(all(type(value) is int and -100000 <= value <= 100000 for value in row['rect']),
                            OWNER_GEOMETRY)
                if role != 'paragraph' and MARKER in projections(row):
                    with operation(OWNER_TEXT):
                        attributes = node.getAttributes()
                        require(isinstance(attributes, (tuple, list)) and len(attributes) <= 80 and
                                all(type(item) is str for item in attributes), OWNER_TEXT)
                        row['tags'] = tuple(item for item in attributes if item.startswith('tag:'))
    require(len(frames) == 1 and inside(history, frames[0]) and
            nodes[frames[0]][1]['name'] == 'Kareero', OWNER_BINDING)
    with operation(OWNER_BRIDGE):
        if bridge_pin is not None:
            bridge.verify([node for node, _, _ in nodes.values()])
            require(tuple(identity(member, OWNER_BRIDGE) for member in bridge.edge) == bridge_pin, OWNER_BRIDGE)
    final_count, (final_path, final_node) = owned_roots(OWNER_FINAL)
    with operation(OWNER_FINAL):
        require(final_count == root_count and final_path == root_path and
                identity(final_node, OWNER_FINAL) == nodes[root_path][1]['identity'] and
                all(process_start(process) == start and belongs(process, pid) for process, start in observed.items()) and
                process_start(pid) == generation, OWNER_FINAL)
    return [row for _, row, _ in nodes.values()]


def worker_request(raw):
    with operation(OWNER_ENVELOPE):
        require(type(raw) is bytes and 0 < len(raw) <= 256, OWNER_ENVELOPE)
        decoded = json.loads(raw)
        require(type(decoded) is list and len(decoded) == 3, OWNER_ENVELOPE)
        pid, generation, times = decoded
        require(type(pid) is int and 1 < pid < 2**31 and type(generation) is str and
                re.fullmatch(r'[0-9]{1,20}', generation) is not None and type(times) is list, OWNER_ENVELOPE)
        check_times(times, OWNER_ENVELOPE)
        return pid, generation, times


def verify_indexed_history(window, times, *, capture=None):
    if capture is not None:
        verify_samples(capture, times, window.active)
        return
    deadline = time.monotonic() + READ_WINDOW
    with operation(OWNER_WINDOW):
        require(window.active() is not False, OWNER_WINDOW)
        pid, generation, owner = window.process.pid, window.generation, window.window
    with operation(OWNER_ENVELOPE):
        check_times(times, OWNER_ENVELOPE)
        request = json.dumps([pid, generation, list(times)], ensure_ascii=True).encode('ascii')
        worker_request(request)
    remaining = deadline - time.monotonic()
    require(remaining > 0, OWNER_DEADLINE)
    with operation(OWNER_START):
        try:
            response = subprocess.run(
                ['/usr/bin/python3', '-EsB', str(Path(__file__).resolve())],
                input=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                timeout=remaining, check=False,
            )
        except subprocess.TimeoutExpired:
            raise OwnerFailure(OWNER_DEADLINE) from None
        require(response.returncode == 0, OWNER_START)
    with operation(OWNER_ENVELOPE):
        require(type(response.stdout) is bytes, OWNER_ENVELOPE)
        if response.stdout != OK:
            for reason in OWNER_FAILURES:
                if response.stdout == (reason + '\n').encode('ascii'):
                    raise OwnerFailure(reason)
            require(False, OWNER_ENVELOPE)
    require(time.monotonic() < deadline, OWNER_DEADLINE)
    with operation(OWNER_FINAL):
        require(window.active() is not False and
                (window.process.pid, window.generation, window.window) == (pid, generation, owner), OWNER_FINAL)
    require(time.monotonic() < deadline, OWNER_DEADLINE)


def worker():
    from os import geteuid

    try:
        with operation(OWNER_ENVELOPE):
            pid, generation, times = worker_request(sys.stdin.buffer.read(257))
        with operation(OWNER_ROOTS):
            require((Path('/proc') / str(pid)).stat().st_uid == geteuid(), OWNER_ROOTS)
        verify_samples(lambda: capture_native(pid, generation), times, lambda: True, geometry_reason=OWNER_GEOMETRY)
        result = OK
    except OwnerFailure as refused:
        result = (refused.reason + '\n').encode('ascii')
    except Exception:
        result = (OWNER_READ + '\n').encode('ascii')
    sys.stdout.buffer.write(result)


if __name__ == '__main__':
    worker()
