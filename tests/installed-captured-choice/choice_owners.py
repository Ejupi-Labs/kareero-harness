"""Independently bind restored Agent history to its native indexed list."""

import json
from pathlib import Path
import re
import subprocess
import sys
import time


OWNER_READ = 'choice-packet-history-owner-read'
OWNER_BINDING = 'choice-packet-history-owner-binding'
OWNER_CHANGED = 'choice-packet-history-owner-changed'
OWNER_FAILURES = frozenset({OWNER_READ, OWNER_BINDING, OWNER_CHANGED})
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


def normalized(value):
    require(type(value) is str and len(value) <= MAX_TEXT)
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


def rectangle(row):
    rect = row.get('rect')
    require(type(rect) in (tuple, list) and len(rect) == 4 and
            all(type(value) is int and -100000 <= value <= 100000 for value in rect) and
            rect[2] > 0 and rect[3] > 0)
    return tuple(rect)


def agreeing_labels(carriers):
    require(1 <= len(carriers) <= 2)
    first, *rest = carriers
    rect = rectangle(first)
    for carrier in rest:
        require(rectangle(carrier) == rect and carrier['role'] != first['role'])


def prove_owners(rows, times):
    """Return a private identity and projection pin for both exact saved rows."""
    require(isinstance(times, (list, tuple)) and len(times) == 2 and
            all(type(when) is str and TIME.fullmatch(when) for when in times) and times[0] != times[1])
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
            agreeing_labels(dates)
            require(all(any(inside(row['path'], date_row['path']) for date_row in dates)
                        for row in bare_times) or not bare_times)
            dated = dates + bare_times
        else:
            agreeing_labels(bare_times)
            require(all(any(inside(row['path'], prefix_path) for prefix_path in prefixes) for row in bare_times))
            dated = bare_times
        if index == 0:
            agreeing_labels(markers)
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
    ownership = tuple((path, row['identity'], row['role'], tuple(sorted(row['states'])), row['name'])
                      for path, row in indexed.items()
                      if path == common or inside(path, common) or inside(common, path))
    facts = tuple((path, tuple(sorted(projections(indexed[path]))), rectangle(indexed[path]))
                  for path in selected_paths)
    return ownership, facts


def verify_samples(capture, times, active):
    def observe():
        try:
            require(active() is not False, OWNER_READ)
            result = prove_owners(capture(), times)
            require(active() is not False, OWNER_READ)
            return result
        except OwnerFailure:
            raise
        except Exception:
            raise OwnerFailure(OWNER_READ) from None

    first = observe()
    require(observe() == first, OWNER_CHANGED)


def capture_native(pid, generation):
    """Read one complete owned tree. Inspect text only in the candidate history."""
    from installed_desktop_window import belongs, process_start
    import pyatspi as at

    desktop = at.Registry.getDesktop(0)
    require(process_start(pid) == generation, OWNER_READ)
    def owned_roots():
        desktop.clear_cache()
        count = desktop.childCount
        require(type(count) is int and 0 <= count <= MAX_NODES, OWNER_READ)
        roots = []
        for slot in range(count):
            node = desktop.getChildAtIndex(slot)
            require(node is not None, OWNER_READ)
            if belongs(node.get_process_id(), pid):
                roots.append(((slot,), node))
        require(len(roots) == 1, OWNER_READ)
        return count, roots

    count, roots = owned_roots()

    def identity(node):
        owner, path = node.app.bus_name, node.path
        require(type(owner) is str and re.fullmatch(r':[0-9]{1,10}\.[0-9]{1,10}', owner) is not None and
                type(path) is str and len(path) <= 180 and re.fullmatch(r'(?:/[A-Za-z0-9_]+)+', path) is not None,
                OWNER_READ)
        return owner, path

    observed, nodes, seen = {}, {}, set()
    states = ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'DEFUNCT', 'EDITABLE', 'BUSY')
    owner_slots = roots[0][0]
    root_process = roots[0][1].get_process_id()
    require(root_process == pid, OWNER_READ)

    def walk(path, node):
        require(node is not None and len(nodes) < MAX_NODES and len(path) <= MAX_DEPTH + 1, OWNER_READ)
        node.clear_cache()
        owner_pid = node.get_process_id()
        if owner_pid not in observed:
            require(type(owner_pid) is int and belongs(owner_pid, pid), OWNER_READ)
            observed[owner_pid] = process_start(owner_pid)
        handle = identity(node)
        require(handle not in seen, OWNER_READ)
        seen.add(handle)
        role, children = node.getRoleName(), node.childCount
        require(type(role) is str and bool(role) and type(children) is int and 0 <= children <= MAX_NODES,
                OWNER_READ)
        role = 'section-text' if role == 'section' and children == 0 else role
        row = dict(path=path, identity=handle, role=role, name='', text='', states=frozenset(), rect=None)
        if role in BUTTONS | {'frame', 'window'}:
            name = node.name
            row['name'] = normalized('' if name is None else name)
        nodes[path] = node, row, children
        for slot in range(children):
            walk((*path, slot), node.getChildAtIndex(slot))

    for path, node in roots:
        walk(path, node)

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
            state = node.getState()
            row['states'] = frozenset(flag for flag in states if state.contains(getattr(at, 'STATE_' + flag)))
            require('DEFUNCT' not in row['states'], OWNER_READ)
        if row['role'] in {'frame', 'window'} and {'VISIBLE', 'SHOWING'} <= row['states']:
            frames.append(path)
        if not in_history:
            continue
        if path != history:
            parent = node.get_parent()
            require(parent is not None and identity(parent) == nodes[path[:-1]][1]['identity'] and
                    parent.getChildAtIndex(path[-1]) == node, OWNER_BINDING)
        require(node.childCount == children, OWNER_CHANGED)
        role = row['role']
        if role in LABEL_ROLES | {'list item', 'section', 'panel', 'grouping', 'filler'}:
            name = node.name
            row['name'] = normalized('' if name is None else name)
            interfaces = node.get_interfaces()
            require(isinstance(interfaces, (tuple, list)) and len(interfaces) <= 40 and
                    all(type(interface) is str for interface in interfaces), OWNER_READ)
            if set(interfaces) & {'Text', 'org.a11y.atspi.Text'}:
                text = node.queryText()
                length = text.characterCount
                require(type(length) is int and 0 <= length <= MAX_TEXT, OWNER_READ)
                value = text.getText(0, length) if length else ''
                require(type(value) is str and len(value) == length, OWNER_READ)
                row['text'] = normalized(value)
            if role in LABEL_ROLES and 'VISIBLE' in row['states'] and projections(row):
                box = node.queryComponent().getExtents(at.DESKTOP_COORDS)
                row['rect'] = (box.x, box.y, box.width, box.height)
                if role != 'paragraph' and MARKER in projections(row):
                    attributes = node.getAttributes()
                    require(isinstance(attributes, (tuple, list)) and len(attributes) <= 80 and
                            all(type(item) is str for item in attributes), OWNER_READ)
                    row['tags'] = tuple(item for item in attributes if item.startswith('tag:'))
    require(len(frames) == 1 and inside(history, frames[0]) and
            nodes[frames[0]][1]['name'] == 'Kareero', OWNER_BINDING)
    final_count, final_roots = owned_roots()
    require(final_count == count and final_roots[0][0] == owner_slots and
            identity(final_roots[0][1]) == nodes[owner_slots][1]['identity'] and
            all(process_start(process) == start and belongs(process, pid) for process, start in observed.items()) and
            process_start(pid) == generation, OWNER_CHANGED)
    return [row for _, row, _ in nodes.values()]


def verify_indexed_history(window, times, *, capture=None):
    if capture is not None:
        verify_samples(capture, times, window.active)
        return
    deadline = time.monotonic() + READ_WINDOW
    try:
        require(window.active() is not False, OWNER_READ)
        pid, generation, owner = window.process.pid, window.generation, window.window
        remaining = deadline - time.monotonic()
        require(remaining > 0, OWNER_READ)
        request = json.dumps([pid, generation, list(times)], ensure_ascii=True).encode('ascii')
        response = subprocess.run(
            ['/usr/bin/python3', '-EsB', str(Path(__file__).resolve())],
            input=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            timeout=remaining, check=False,
        )
        require(window.active() is not False and time.monotonic() < deadline, OWNER_READ)
        require((window.process.pid, window.generation, window.window) == (pid, generation, owner), OWNER_CHANGED)
        require(response.returncode == 0, OWNER_READ)
        if response.stdout != OK:
            for reason in OWNER_FAILURES:
                if response.stdout == (reason + '\n').encode('ascii'):
                    raise OwnerFailure(reason)
            require(False, OWNER_READ)
    except OwnerFailure:
        raise
    except Exception:
        raise OwnerFailure(OWNER_READ) from None


def worker():
    from os import geteuid

    try:
        raw = sys.stdin.buffer.read(257)
        require(0 < len(raw) <= 256, OWNER_READ)
        pid, generation, times = json.loads(raw)
        require(type(pid) is int and 1 < pid < 2**31 and type(generation) is str and
                re.fullmatch(r'[0-9]{1,20}', generation) is not None and
                (Path('/proc') / str(pid)).stat().st_uid == geteuid(), OWNER_READ)
        verify_samples(lambda: capture_native(pid, generation), times, lambda: True)
        result = OK
    except OwnerFailure as refused:
        result = (refused.reason + '\n').encode('ascii')
    except Exception:
        result = (OWNER_READ + '\n').encode('ascii')
    sys.stdout.buffer.write(result)


if __name__ == '__main__':
    worker()
