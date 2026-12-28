"""Independently bind restored Agent history to its native indexed list."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time


OWNER_READ = 'choice-packet-history-owner-read'
OWNER_BINDING = 'choice-packet-history-owner-binding'
OWNER_HISTORY_LIST = 'choice-packet-history-owner-history-list'
OWNER_FRAME_COUNT = 'choice-packet-history-owner-frame-count'
OWNER_FRAME_CONTAINMENT = 'choice-packet-history-owner-frame-containment'
OWNER_FRAME_NAME = 'choice-packet-history-owner-frame-name'
OWNER_INDEX = 'choice-packet-history-owner-index'
OWNER_ACTION_COUNT = 'choice-packet-history-owner-action-count'
OWNER_ACTION_STATE = 'choice-packet-history-owner-action-state'
OWNER_ITEM_ORDER = 'choice-packet-history-owner-item-order'
OWNER_MEMBERSHIP = 'choice-packet-history-owner-membership'
OWNER_VISIBILITY = 'choice-packet-history-owner-visibility'
OWNER_NUMBERED_VISIBILITY = 'choice-packet-history-owner-numbered-visibility'
OWNER_DATE = 'choice-packet-history-owner-date'
OWNER_TIME = 'choice-packet-history-owner-time'
OWNER_TIME_ORDER = 'choice-packet-history-owner-time-order'
OWNER_DATE_PLACEHOLDER = 'choice-packet-history-owner-date-placeholder'
OWNER_CAPTION = 'choice-packet-history-owner-caption'
OWNER_SELECTION = 'choice-packet-history-owner-selection'
OWNER_SELECTION_ORDER = 'choice-packet-history-owner-selection-order'
OWNER_FOREIGN_MARKER = 'choice-packet-history-owner-foreign-marker'
BINDING_FAILURES = frozenset({
    OWNER_HISTORY_LIST, OWNER_FRAME_COUNT, OWNER_FRAME_CONTAINMENT, OWNER_FRAME_NAME,
    OWNER_INDEX, OWNER_ACTION_COUNT, OWNER_ACTION_STATE, OWNER_ITEM_ORDER, OWNER_MEMBERSHIP,
    OWNER_VISIBILITY, OWNER_NUMBERED_VISIBILITY, OWNER_DATE, OWNER_TIME, OWNER_TIME_ORDER,
    OWNER_DATE_PLACEHOLDER, OWNER_CAPTION, OWNER_SELECTION, OWNER_SELECTION_ORDER, OWNER_FOREIGN_MARKER,
})
OWNER_BUTTON = 'choice-packet-history-owner-button'
OWNER_LIST = 'choice-packet-history-owner-list'
OWNER_AGGREGATE = 'choice-packet-history-owner-aggregate'
OWNER_MARKER = 'choice-packet-history-owner-marker'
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
BRIDGE_SHAPE = OWNER_BRIDGE + '-shape'
BRIDGE_PROCESS = OWNER_BRIDGE + '-process'
BRIDGE_HOST = OWNER_BRIDGE + '-host'
BRIDGE_REPEAT = OWNER_BRIDGE + '-repeat'
BRIDGE_PARENT_ALIAS = OWNER_BRIDGE + '-parent-alias'
BRIDGE_SENDER = OWNER_BRIDGE + '-sender'
BRIDGE_INITIAL = OWNER_BRIDGE + '-initial'
BRIDGE_IDENTITY_CHANGED = OWNER_BRIDGE + '-identity-changed'
BRIDGE_FINAL = OWNER_BRIDGE + '-final'
BRIDGE_FAILURES = frozenset({
    BRIDGE_SHAPE, BRIDGE_PROCESS, BRIDGE_HOST, BRIDGE_REPEAT, BRIDGE_PARENT_ALIAS,
    BRIDGE_SENDER, BRIDGE_INITIAL, BRIDGE_IDENTITY_CHANGED, BRIDGE_FINAL,
})
OWNER_FAILURES = frozenset({
    OWNER_READ, OWNER_BINDING, OWNER_BUTTON, OWNER_LIST, OWNER_AGGREGATE, OWNER_MARKER, OWNER_CHANGED, OWNER_WINDOW, OWNER_START, OWNER_DEADLINE, OWNER_ENVELOPE,
    OWNER_IMPORT, OWNER_ROOTS, OWNER_DESCENDANT, OWNER_IDENTITY, OWNER_TRAVERSAL, OWNER_CHILD,
    OWNER_TEXT, OWNER_STATE, OWNER_GEOMETRY, OWNER_FINAL, OWNER_BRIDGE,
}) | BRIDGE_FAILURES | BINDING_FAILURES
MAX_NODES, MAX_DEPTH, MAX_TEXT = 2200, 55, 14000
BUTTONS = {'button', 'push button'}
LABEL_ROLES = {'label', 'paragraph', 'section-text', 'static', 'text', 'time'}
TIME = re.compile(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?(?:Z|[+-]\d\d:\d\d)', re.ASCII)
ACTIONS = ('Open saved version 2', 'Open saved version 1')
MARKER = 'Selected in Agent · Version 2'
READ_WINDOW = 15
OK = b'owners-verified\n'
DBUS = 'org.freedesktop.DBus'
DBUS_PATH = '/org/freedesktop/DBus'
ACCESSIBILITY = 'org.a11y.Bus'
ACCESSIBILITY_PATH = '/org/a11y/bus'
UNIQUE = re.compile(r':[0-9]{1,10}\.[0-9]{1,10}', re.ASCII)
WELL_KNOWN = re.compile(r'[A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z_][A-Za-z0-9_-]*)+', re.ASCII)
LOCAL_BUS = re.compile(r'unix:(path|abstract)=(/[A-Za-z0-9_./-]+)(?:,guid=([a-f0-9]{32}))?', re.ASCII)
MAX_SENDERS, MAX_BUS_READS = 32, 240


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
    require(isinstance(rows, (tuple, list)) and 1 <= len(rows) <= MAX_NODES, OWNER_INDEX)
    indexed, identities, next_slot = {}, set(), {}
    previous = None
    for row in rows:
        require(type(row) is dict and type(row.get('name')) is str and type(row.get('text')) is str, OWNER_INDEX)
        path = row.get('path')
        identity = row.get('identity')
        require(type(path) is tuple and 1 <= len(path) <= MAX_DEPTH + 1 and
                all(type(slot) is int and 0 <= slot < MAX_NODES for slot in path) and
                (type(identity) is str and 0 < len(identity) <= MAX_TEXT or
                 type(identity) is tuple and len(identity) == 2 and
                 all(type(value) is str and 0 < len(value) <= MAX_TEXT for value in identity)) and
                identity not in identities and (previous is None or path > previous), OWNER_INDEX)
        require(type(row.get('role')) is str and isinstance(row.get('states'), (set, frozenset)) and
                'DEFUNCT' not in row['states'], OWNER_INDEX)
        if previous is not None:
            parent = path[:-1]
            require(parent in indexed and path[-1] == next_slot.get(parent, 0), OWNER_INDEX)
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


def agreeing_labels(carriers, geometry_reason, reason):
    require(1 <= len(carriers) <= 2, reason)
    first, *rest = carriers
    rect = rectangle(first, geometry_reason)
    for carrier in rest:
        require(rectangle(carrier, geometry_reason) == rect and carrier['role'] != first['role'], reason)


def numbered_history(indexed, items, buttons, times, geometry_reason):
    """Accept only the complete independently measured two-object representation."""
    selected=[]
    for index,(item,button,when) in enumerate(zip(items,buttons,times)):
        prefix=('Latest' if index==0 else 'Saved') + ' · '
        date=prefix+when
        caption=date + (' ' + MARKER if index==0 else '')
        item_row=indexed[item]
        require(normalized(item_row['name'])==caption and
                normalized(item_row['text'])=='\ufffc\ufffc '+caption, OWNER_AGGREGATE)
        rectangle(item_row,geometry_reason)
        expected=[item+(0,),item+(1,),item+(2,)]+([item+(3,)] if index==0 else [])
        require([path for path in indexed if path[:-1]==item]==expected and button==item+(1,), OWNER_LIST)
        ordinal=indexed[expected[0]]
        require(ordinal['role']=='text' and normalized(ordinal['name'])=='' and
                normalized(ordinal['text'])==str(index+1)+'.' and 'VISIBLE' in ordinal['states'], OWNER_LIST)
        require(not any(path[:-1] in (expected[0],button) for path in indexed), OWNER_LIST)
        rectangle(ordinal,geometry_reason)
        rectangle(indexed[button],geometry_reason)
        date_path=item+(2,); date_row=indexed[date_path]
        require(date_row['role']=='paragraph' and normalized(date_row['name'])=='' and
                normalized(date_row['text'])==date and 'VISIBLE' in date_row['states'], OWNER_AGGREGATE)
        rectangle(date_row,geometry_reason)
        time_path=date_path+(0,)
        require([path for path in indexed if path[:-1]==date_path]==[time_path], OWNER_LIST)
        time_row=indexed[time_path]
        require(time_row['role'] in {'static','time'} and normalized(time_row['name'])=='' and
                normalized(time_row['text'])==when and time_row.get('tags') == ('tag:time',) and
                'VISIBLE' in time_row['states'], OWNER_AGGREGATE)
        require(not any(path[:-1]==time_path for path in indexed), OWNER_LIST)
        rectangle(time_row,geometry_reason)
        selected.extend((date_path,time_path))
        if index==0:
            marker_path=item+(3,); marker=indexed[marker_path]
            require(marker['role']=='paragraph' and normalized(marker['name'])=='' and
                    normalized(marker['text'])==MARKER and 'VISIBLE' in marker['states'] and
                    not any(path[:-1]==marker_path for path in indexed), OWNER_MARKER)
            rectangle(marker,geometry_reason); selected.append(marker_path)
    return selected


def prove_owners(rows, times, *, geometry_reason=OWNER_BINDING):
    """Return a private identity and projection pin for both exact saved rows."""
    check_times(times)
    indexed = indexed_rows(rows)
    numbered = any(row['role']=='list item' and '\ufffc\ufffc' in row['text'] for row in indexed.values())
    buttons = []
    items = []
    for name in ACTIONS:
        matched = [path for path, row in indexed.items() if row['name'] == name]
        require(len(matched) == 1, OWNER_BUTTON if numbered else OWNER_ACTION_COUNT)
        button = matched[0]
        row = indexed[button]
        require(row['role'] in BUTTONS and {'VISIBLE', 'ENABLED', 'SENSITIVE'} <= row['states'] and
                not {'EDITABLE', 'BUSY'} & row['states'], OWNER_BUTTON if numbered else OWNER_ACTION_STATE)
        ancestors = [button[:depth] for depth in range(1, len(button))
                     if indexed[button[:depth]]['role'] == 'list item']
        require(len(ancestors) == 1, OWNER_LIST if numbered else OWNER_MEMBERSHIP)
        buttons.append(button)
        items.append(ancestors[0])
    latest, earlier = items
    require(latest < earlier and latest[:-1] == earlier[:-1] and bool(latest[:-1]), OWNER_LIST if numbered else OWNER_ITEM_ORDER)
    common = latest[:-1]
    require(indexed[common]['role'] == 'list', OWNER_LIST if numbered else OWNER_MEMBERSHIP)
    require('VISIBLE' in indexed[common]['states'], OWNER_LIST if numbered else OWNER_VISIBILITY)
    require(tuple(path for path in indexed if path[:-1] == common) == (latest, earlier),
            OWNER_LIST if numbered else OWNER_MEMBERSHIP)
    require(all('VISIBLE' in indexed[item]['states'] and not {'EDITABLE', 'BUSY'} & indexed[item]['states']
                for item in (*items, common)), OWNER_NUMBERED_VISIBILITY if numbered else OWNER_VISIBILITY)

    # Other lists on the same page can also have counters and buttons.
    if any('\ufffc\ufffc' in indexed[path]['text'] for path in items):
        selected_paths = numbered_history(indexed, items, buttons, times, geometry_reason)
    else:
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
                    require(index == 0, OWNER_FOREIGN_MARKER)
                    require('VISIBLE' in row['states'], OWNER_SELECTION)
                    # An exact aggregate may repeat its own caption. The independent
                    # paragraph below is still mandatory and must occur after the date.
                    caption = {date + gap + MARKER for gap in ('', ' ')}
                    if path == item:
                        allowed = caption | {lead + gap + value for value in caption for gap in ('', ' ')
                                             for lead in (ACTIONS[index], '\ufffc')}
                        require(values <= allowed | {date, when, ACTIONS[index], '\ufffc'}, OWNER_CAPTION)
                        continue
                    if row['role'] in {'section', 'panel', 'grouping', 'filler'} and values & caption:
                        require(values <= caption | {date, when}, OWNER_CAPTION)
                        continue
                    require(values == {MARKER} and row['role'] in LABEL_ROLES, OWNER_SELECTION)
                    require(path > button, OWNER_SELECTION_ORDER)
                    markers.append(row)
                    continue
                if row['role'] not in LABEL_ROLES or path <= button:
                    continue
                if values & {date, when, prefix, prefix + ' \ufffc', prefix + '\ufffc'}:
                    require(values <= {date, when, prefix, prefix + ' \ufffc', prefix + '\ufffc'} and
                            'VISIBLE' in row['states'], OWNER_DATE if date in values or when not in values else OWNER_TIME)
                    if date in values:
                        dates.append(row)
                    elif when in values:
                        bare_times.append(row)
                    else:
                        prefixes.append(path)
                elif any(TIME.search(value) or value.startswith(('Latest ·', 'Saved ·')) for value in values):
                    # This is still a refusal. A placeholder cannot prove a
                    # separate visible paragraph on the selected row.
                    if row['role'] == 'section-text' and values <= {date + '\ufffc', date + ' \ufffc'}:
                        raise OwnerFailure(OWNER_DATE_PLACEHOLDER)
                    raise OwnerFailure(OWNER_TIME if any(TIME.fullmatch(value) for value in values) else OWNER_DATE)
            if dates:
                agreeing_labels(dates, geometry_reason, OWNER_DATE)
                require(all(any(inside(row['path'], date_row['path']) for date_row in dates)
                            for row in bare_times) or not bare_times, OWNER_TIME_ORDER)
                dated = dates + bare_times
            else:
                agreeing_labels(bare_times, geometry_reason, OWNER_TIME)
                require(all(any(inside(row['path'], prefix_path) for prefix_path in prefixes) for row in bare_times),
                        OWNER_TIME_ORDER)
                dated = bare_times
            if index == 0:
                agreeing_labels(markers, geometry_reason, OWNER_SELECTION)
                require(any(row['role'] == 'paragraph' or row.get('tags') == ('tag:p',) for row in markers), OWNER_SELECTION)
                require(all(max(date_row['path'] for date_row in dated) < marker['path'] for marker in markers),
                        OWNER_SELECTION_ORDER)
            else:
                require(not markers, OWNER_FOREIGN_MARKER)
            selected_paths.extend(row['path'] for row in dated + markers)

    require(not any(
        any('Selected in' in value or value == 'Selected' for value in projections(row))
        for path, row in indexed.items()
        if not any(path == item or inside(path, item) for item in items) and row['role'] in LABEL_ROLES
    ), OWNER_FOREIGN_MARKER)
    ownership = tuple((path, row['identity'], row['role'], tuple(sorted(row['states'])), row['name'],
                       row.get('bridge'), row.get('bus_binding'), row.get('tags'))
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


def current_process(pid):
    """Pin the Unix effective UID and start time for an already admitted peer."""
    with operation(OWNER_IDENTITY):
        proc = Path('/proc') / str(pid)
        require(proc.stat().st_uid == os.geteuid(), OWNER_IDENTITY)
        with (proc / 'status').open(encoding='ascii') as source:
            status = source.read(16385)
        uid = re.search(r'^Uid:[ \t]+[0-9]+[ \t]+([0-9]+)[ \t]+[0-9]+[ \t]+[0-9]+$', status, re.M | re.ASCII)
        require(len(status) <= 16384 and uid is not None, OWNER_IDENTITY)
        with (proc / 'stat').open(encoding='ascii') as source:
            raw = source.read(4097)
        generation = raw.rsplit(')', 1)[1].split()[19]
        require(len(raw) <= 4096 and re.fullmatch(r'[0-9]{1,20}', generation), OWNER_IDENTITY)
        return int(uid[1]), generation


def local_address(value, runtime):
    require(type(value) is str and len(value) <= 255, OWNER_IDENTITY)
    match = LOCAL_BUS.fullmatch(value)
    require(match is not None, OWNER_IDENTITY)
    kind, target, guid = match.groups()
    path = Path(target)
    require(path.as_posix() == target and '..' not in path.parts and path != Path('/tmp') and path != runtime and
            (path.is_relative_to('/tmp') or path.is_relative_to(runtime)), OWNER_IDENTITY)
    return kind, path, guid


def positive_uint(value, *, minimum=0):
    require(type(value) is int and minimum <= value < 2**32, OWNER_IDENTITY)
    return value


class BusReads:
    """Only typed, bounded calls to already active peers of the private buses."""

    def __init__(self, gio, glib, deadline):
        self.gio, self.glib, self.deadline, self.calls = gio, glib, deadline, 0

    def call(self, bus, dest, path, interface, method, signature, request=None):
        require(not bus.is_closed() and self.calls < MAX_BUS_READS, OWNER_IDENTITY)
        remaining = int((self.deadline - time.monotonic()) * 1000)
        require(remaining > 0, OWNER_DEADLINE)
        self.calls += 1
        args = None if request is None else self.glib.Variant('(s)', (request,))
        reply = bus.call_sync(dest, path, interface, method, args, self.glib.VariantType.new(signature),
                              self.gio.DBusCallFlags.NO_AUTO_START, min(remaining, 250), None)
        require(time.monotonic() < self.deadline, OWNER_DEADLINE)
        require(reply is not None and reply.get_type_string() == signature, OWNER_IDENTITY)
        result = reply.unpack()
        require(type(result) is tuple and len(result) == 1, OWNER_IDENTITY)
        return result[0]

    def unique(self, bus, name):
        value = self.call(bus, DBUS, DBUS_PATH, DBUS, 'GetNameOwner', '(s)', name)
        require(type(value) is str and UNIQUE.fullmatch(value), OWNER_IDENTITY)
        return value

    def peer(self, bus, unique, uid, *, expected_pid=None):
        actual_uid = positive_uint(self.call(bus, DBUS, DBUS_PATH, DBUS, 'GetConnectionUnixUser', '(u)', unique))
        require(actual_uid == uid, OWNER_IDENTITY)
        pid = positive_uint(self.call(bus, DBUS, DBUS_PATH, DBUS, 'GetConnectionUnixProcessID', '(u)', unique), minimum=2)
        require(expected_pid is None or pid == expected_pid, OWNER_IDENTITY)
        effective, start = current_process(pid)
        require(effective == uid, OWNER_IDENTITY)
        return pid, uid, start


class NativeOwners:
    """Resolve and retain only bus names present in one owned native sample."""

    def __init__(self, reads, session, accessibility, service, address):
        self.reads, self.session, self.accessibility = reads, session, accessibility
        self.service, self.address = service, address
        self.names, self.peers = {}, {}

    def begin(self):
        self.names, self.peers = {}, {}
        unique = self.reads.unique(self.session, ACCESSIBILITY)
        require(unique == self.service[0] and self.reads.peer(self.session, unique, os.geteuid(),
                                                              expected_pid=self.service[1][0]) == self.service[1],
                OWNER_IDENTITY)

    def bind(self, raw, pid):
        require(type(raw) is str and 0 < len(raw) <= 255, OWNER_IDENTITY)
        named = not UNIQUE.fullmatch(raw)
        require(not named or WELL_KNOWN.fullmatch(raw), OWNER_IDENTITY)
        if raw not in self.names:
            require(len(self.names) < MAX_SENDERS, OWNER_IDENTITY)
            unique = self.reads.unique(self.accessibility, raw) if named else raw
            if unique not in self.peers:
                self.peers[unique] = self.reads.peer(self.accessibility, unique, os.geteuid(), expected_pid=pid)
            self.names[raw] = unique
        unique = self.names[raw]
        require(self.peers[unique][0] == pid, OWNER_IDENTITY)
        return unique

    def finish(self):
        unique = self.reads.unique(self.session, ACCESSIBILITY)
        require(unique == self.service[0] and self.reads.peer(self.session, unique, os.geteuid(),
                                                              expected_pid=self.service[1][0]) == self.service[1],
                OWNER_FINAL)
        current = self.reads.call(self.session, unique, ACCESSIBILITY_PATH, ACCESSIBILITY, 'GetAddress', '(s)')
        require(current == self.address, OWNER_FINAL)
        for raw, unique in self.names.items():
            if raw != unique:
                require(self.reads.unique(self.accessibility, raw) == unique, OWNER_FINAL)
        for unique, original in self.peers.items():
            require(self.reads.peer(self.accessibility, unique, os.geteuid(), expected_pid=original[0]) == original,
                    OWNER_FINAL)
        return self.service, tuple(sorted(self.names.items())), tuple(sorted(self.peers.items()))


@contextmanager
def private_owners(deadline):
    with operation(OWNER_IMPORT):
        from gi.repository import Gio, GLib

    def connect(address, runtime):
        kind, path, _ = local_address(address, runtime)
        if kind == 'path':
            info = path.lstat()
            require(stat.S_ISSOCK(info.st_mode) and info.st_uid == os.geteuid() and path.resolve(strict=True) == path,
                    OWNER_IDENTITY)
        flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
        bus = Gio.DBusConnection.new_for_address_sync(address, flags, None, None)
        # Keep a disconnected peer a controlled refusal.
        connections.append(bus)
        bus.set_exit_on_close(False)
        return bus

    connections = []
    failed = True
    previous = os.environ.get('AT_SPI_BUS_ADDRESS')
    installed = False
    try:
        with operation(OWNER_IDENTITY):
            uid = os.geteuid()
            require(uid > 0 and os.getuid() == uid, OWNER_IDENTITY)
            runtime = Path(os.environ['XDG_RUNTIME_DIR'])
            info = runtime.lstat()
            require(runtime.is_absolute() and runtime.resolve(strict=True) == runtime and info.st_uid == uid and
                    stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o700, OWNER_IDENTITY)
            original = os.environ.get('DBUS_SESSION_BUS_ADDRESS')
            session_endpoint = local_address(original, runtime)
            session = connect(original, runtime)
            reads = BusReads(Gio, GLib, deadline)
            service = reads.unique(session, ACCESSIBILITY)
            service_peer = reads.peer(session, service, uid)
            address = reads.call(session, service, ACCESSIBILITY_PATH, ACCESSIBILITY, 'GetAddress', '(s)')
            accessibility_endpoint = local_address(address, runtime)
            require(session_endpoint[:2] != accessibility_endpoint[:2] and
                    (previous is None or local_address(previous, runtime) == accessibility_endpoint), OWNER_IDENTITY)
            accessibility = connect(address, runtime)
            if previous is None:
                # The worker is disposable. Pin the bus before the stock helper
                # imports pyatspi so the observed proxies cannot use another bus.
                os.environ['AT_SPI_BUS_ADDRESS'] = address
                installed = True
            owners = NativeOwners(reads, session, accessibility, (service, service_peer), address)
        yield owners
        failed = False
    finally:
        if installed:
            os.environ.pop('AT_SPI_BUS_ADDRESS', None)
        close_failed = False
        for bus in reversed(connections):
            try:
                if not bus.is_closed() and bus.close_sync(None) is not True:
                    close_failed = True
            except Exception:
                close_failed = True
        if not failed:
            require(not close_failed, OWNER_FINAL)


def native_dependencies():
    with operation(OWNER_IMPORT):
        from installed_desktop_window import belongs, process_start
        from installed_webkit_bridge import WebKitBridge
        import pyatspi as at
    return at, belongs, process_start, WebKitBridge


class OwnedBridgeReference:
    """Give the frozen bridge its native shape with independently bound equality."""

    def __init__(self, node, identify, shared_parent):
        self.node, self.identify, self.shared_parent = node, identify, shared_parent
        self.key, self.raw = identify(node)
        self.comparison = (self.key, self.raw if self.key == shared_parent else None)

    def __eq__(self, other):
        return isinstance(other, OwnedBridgeReference) and self.comparison == other.comparison

    def __getattr__(self, name):
        return getattr(self.node, name)

    def referenced(self, node):
        return None if node is None else OwnedBridgeReference(node, self.identify, self.shared_parent)

    def get_parent(self):
        return self.referenced(self.node.get_parent())

    def getChildAtIndex(self, index):
        return self.referenced(self.node.getChildAtIndex(index))

    def get_application(self):
        return self.referenced(self.node.get_application())


def capture_native(pid, generation, owners):
    """Read one complete owned tree. Inspect text only in the candidate history."""
    at, belongs, process_start, bridge_type = native_dependencies()
    with operation(OWNER_ROOTS):
        desktop = at.Registry.getDesktop(0)
        require(desktop is not None and process_start(pid) == generation, OWNER_ROOTS)
    with operation(OWNER_IDENTITY):
        owners.begin()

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

    def reference(node, reason):
        with operation(reason):
            raw, path = node.app.bus_name, node.path
            require(type(path) is str and len(path) <= 180 and re.fullmatch(r'(?:/[A-Za-z0-9_]+)+', path), reason)
            pid = process(node, reason)
            return (owners.bind(raw, pid), path), raw

    def identity(node, reason=OWNER_IDENTITY):
        return reference(node, reason)[0]

    observed, nodes, seen = {}, {}, set()
    states = ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'DEFUNCT', 'EDITABLE', 'BUSY')
    bridge_pin = None
    bridge_inspection = BRIDGE_INITIAL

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

    def same_reference(one, other, reason):
        return one is not None and other is not None and identity(one, reason) == identity(other, reason)

    def reciprocal(path, node, parent, role):
        nonlocal bridge_pin
        with operation(OWNER_CHILD):
            returned = node.get_parent()
            require(same_reference(parent.getChildAtIndex(path[-1]), node, OWNER_CHILD), OWNER_CHILD)
        require(returned is not None, OWNER_CHILD)
        with operation(OWNER_CHILD):
            # A different raw parent for the embedded pane is itself evidence
            # of the bridge shape. Do not normalize its distinct handles away.
            bridge_edge = role == 'scroll pane' and returned != parent
            if not bridge_edge:
                require(same_reference(returned, parent, OWNER_CHILD) and
                        node.get_index_in_parent() == path[-1], OWNER_CHILD)
                return
        with operation(BRIDGE_SHAPE):
            require(bridge_pin is None and path[-1] == 0 and parent.getRoleName() == 'filler', BRIDGE_SHAPE)
        with operation(BRIDGE_PROCESS):
            embedded = process(node, BRIDGE_PROCESS)
            require(embedded != pid and process(parent, BRIDGE_PROCESS) == embedded and
                    process(returned, BRIDGE_PROCESS) == embedded, BRIDGE_PROCESS)
        with operation(BRIDGE_HOST):
            host_path = path[:-2]
            require(host_path in nodes, BRIDGE_HOST)
            host = nodes[host_path][0]
            require(same_reference(parent.get_parent(), host, BRIDGE_HOST) and process(host, BRIDGE_HOST) == pid,
                    BRIDGE_HOST)
        with operation(BRIDGE_REPEAT):
            refs = tuple(reference(member, BRIDGE_REPEAT) for member in (host, parent, returned, node))
            handles = tuple(key for key, _ in refs)
            parent_alias = None
            if handles[1] == handles[2] and refs[1][1] != refs[2][1]:
                raw_parents = (refs[1][1], refs[2][1])
                require(len(set(handles)) == 3 and nodes[path[:-1]][1]['identity'] == handles[1],
                        BRIDGE_REPEAT)
                require(sum(UNIQUE.fullmatch(raw) is not None for raw in raw_parents) == 1 and
                        sum(WELL_KNOWN.fullmatch(raw) is not None for raw in raw_parents) == 1,
                        BRIDGE_PARENT_ALIAS)
                parent_alias = raw_parents
            else:
                require(len(set(handles)) == 4 and handles[2] not in seen, BRIDGE_REPEAT)
        require(handles[1][0] == handles[2][0] == handles[3][0], BRIDGE_SENDER)
        with operation(BRIDGE_INITIAL):
            def identify_bridge(member):
                return reference(member, bridge_inspection)

            shared_parent = handles[1] if parent_alias is not None else None
            forward, peer, pane = (OwnedBridgeReference(member, identify_bridge, shared_parent)
                                   for member in (parent, returned, node))
            if parent_alias is not None:
                require((forward.key, forward.raw) == refs[1] and (peer.key, peer.raw) == refs[2],
                        BRIDGE_INITIAL)
            bridge.observe(pane, forward, peer, path[-1])
        bridge_pin = (handles, parent_alias)
        return bridge_pin

    def walk(path, node, parent=None):
        require(node is not None and len(nodes) < MAX_NODES and len(path) <= MAX_DEPTH + 1, OWNER_TRAVERSAL)
        owner = process(node)
        with operation(OWNER_TRAVERSAL):
            node.clear_cache()
        require(process(node) == owner, OWNER_DESCENDANT)
        handle = identity(node)
        require(handle not in seen and (bridge_pin is None or handle != bridge_pin[0][2]), OWNER_IDENTITY)
        seen.add(handle)
        with operation(OWNER_TRAVERSAL):
            role, children = node.getRoleName(), node.childCount
            require(type(role) is str and bool(role) and type(children) is int and 0 <= children <= MAX_NODES,
                    OWNER_TRAVERSAL)
        role = 'section-text' if role == 'section' and children == 0 else role
        row = dict(path=path, identity=handle, role=role, name='', text='', states=frozenset(), rect=None)
        if parent is not None:
            checked_bridge = reciprocal(path, node, parent, role)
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
    history_owners = {path[:depth] for path in candidates for depth in range(1, len(path))
              if nodes[path[:depth]][1]['role'] == 'list'}
    require(len(history_owners) == 1, OWNER_HISTORY_LIST)
    history, = history_owners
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
                        same_reference(expected_parent.getChildAtIndex(path[-1]), node, OWNER_CHILD) and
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
        if role in LABEL_ROLES | BUTTONS | {'list item'} and 'VISIBLE' in row['states'] and projections(row):
            with operation(OWNER_GEOMETRY):
                box = node.queryComponent().getExtents(at.DESKTOP_COORDS)
                row['rect'] = (box.x, box.y, box.width, box.height)
                require(all(type(value) is int and -100000 <= value <= 100000 for value in row['rect']),
                        OWNER_GEOMETRY)
            if (role != 'paragraph' and MARKER in projections(row)) or (role in {'static', 'time'} and TIME.fullmatch(row['text'])):
                with operation(OWNER_TEXT):
                    attributes = node.getAttributes()
                    require(isinstance(attributes, (tuple, list)) and len(attributes) <= 80 and
                            all(type(item) is str for item in attributes), OWNER_TEXT)
                    row['tags'] = tuple(item for item in attributes if item.startswith('tag:'))
    require(len(frames) == 1, OWNER_FRAME_COUNT)
    require(inside(history, frames[0]), OWNER_FRAME_CONTAINMENT)
    require(nodes[frames[0]][1]['name'] == 'Kareero', OWNER_FRAME_NAME)
    if bridge_pin is not None:
        with operation(BRIDGE_IDENTITY_CHANGED):
            host, forward, returned, pane = bridge.edge
            handles, parent_alias = bridge_pin
            require(all(ref.key in seen for ref in (host, forward, pane)) and
                    (returned.key not in seen if parent_alias is None else returned.key == forward.key),
                    BRIDGE_IDENTITY_CHANGED)
            final_refs = tuple(reference(ref.node, BRIDGE_IDENTITY_CHANGED) for ref in bridge.edge)
            require(tuple(key for key, _ in final_refs) == handles and
                    (parent_alias is None or tuple(raw for _, raw in final_refs[1:3]) == parent_alias),
                    BRIDGE_IDENTITY_CHANGED)
        bridge_inspection = BRIDGE_FINAL
        with operation(BRIDGE_FINAL):
            bridge.verify([host, forward, pane])
    final_count, (final_path, final_node) = owned_roots(OWNER_FINAL)
    with operation(OWNER_FINAL):
        require(final_count == root_count and final_path == root_path and
                identity(final_node, OWNER_FINAL) == nodes[root_path][1]['identity'] and
                all(process_start(process) == start and belongs(process, pid) for process, start in observed.items()) and
                process_start(pid) == generation, OWNER_FINAL)
        nodes[root_path][1]['bus_binding'] = owners.finish()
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
    deadline = time.monotonic() + READ_WINDOW
    try:
        with operation(OWNER_ENVELOPE):
            pid, generation, times = worker_request(sys.stdin.buffer.read(257))
        with operation(OWNER_ROOTS):
            require((Path('/proc') / str(pid)).stat().st_uid == os.geteuid(), OWNER_ROOTS)
        with private_owners(deadline) as owners:
            verify_samples(lambda: capture_native(pid, generation, owners), times, lambda: True,
                           geometry_reason=OWNER_GEOMETRY)
        require(time.monotonic() < deadline, OWNER_DEADLINE)
        result = OK
    except OwnerFailure as refused:
        result = (refused.reason + '\n').encode('ascii')
    except Exception:
        result = (OWNER_READ + '\n').encode('ascii')
    sys.stdout.buffer.write(result)


if __name__ == '__main__':
    worker()
