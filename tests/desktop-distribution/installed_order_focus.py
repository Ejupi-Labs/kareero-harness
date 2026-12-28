"""One real Return and Tab while the existing native store is reserved."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import select
import sqlite3
import stat
import struct
import subprocess
import sys
import time

from installed_desktop_package import CheckFailure, require
from installed_sourced_cv_records import MATERIALS, file_identity, root_identity
import installed_order_frames as pixels
from installed_order_frames import FRAMES, compare_scales


LOCK = 'order-reservation'
TIME = 'order-interval'
OWNER = 'order-owner'
STATE = 'order-state'
EVENT = 'order-focus-events'
DATA = 'order-evidence'
FAILURES = {LOCK, TIME, OWNER, STATE, EVENT, DATA, pixels.PAINT, pixels.SHIFT, pixels.FILES, pixels.SCALE}
LABELS = {'save': 'Save order', 'check': 'Check saved CV wording', 'undo': 'Undo move',
          'restore': 'Restore previous order'}
PROGRESS = 'Saving order…'
SAVED = 'Saved revision 2.'
NS = 1_000_000_000
now = time.monotonic_ns
EDGE = struct.Struct('!QQ')


def store(root, origin, identity):
    path = root / MATERIALS
    info = path.lstat()
    require(root_identity(root) == origin and stat.S_ISREG(info.st_mode)
            and info.st_uid == os.geteuid() and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o600
            and file_identity(info) == identity and path.resolve(strict=True) == path, LOCK)
    for suffix in ('-wal', '-shm', '-journal'):
        require(not os.path.lexists(str(path) + suffix), LOCK)
    return path


def reserve(root, origin, identity, reader, writer):
    """The child owns the only SQLite handle. Its deadline needs no parent callback."""
    path = store(root, origin, identity)
    db = sqlite3.connect(path.as_uri() + '?mode=rw', uri=True, timeout=0, isolation_level=None)
    try:
        require(db.execute('PRAGMA journal_mode').fetchall() == [('delete',)], LOCK)
        start = now()
        db.execute('BEGIN IMMEDIATE')
        acquired = now()
        store(root, origin, identity)
        require(db.in_transaction and db.total_changes == 0 and acquired - start < 50_000_000, LOCK)
        require(os.write(writer, EDGE.pack(start, acquired)) == EDGE.size, LOCK)
        remaining = max(0, (start + 350_000_000 - now()) / NS)
        ready = select.select([reader], [], [], remaining)[0]
        requested = bool(ready) and os.read(reader, 1) == b'R'
    finally:
        try:
            release = now()
            db.rollback()
            require(not db.in_transaction and not db.total_changes, LOCK)
        finally:
            db.close()
            closed = now()
    require(requested and closed - start <= 400_000_000, TIME)
    require(os.write(writer, EDGE.pack(release, closed)) == EDGE.size, LOCK)


def reply(child):
    require(select.select([child.stdout], [], [], 3)[0], LOCK)
    raw = os.read(child.stdout.fileno(), EDGE.size)
    require(len(raw) == EDGE.size, LOCK)
    return list(EDGE.unpack(raw))


@contextmanager
def reservation(root, seed, report):
    identity = seed.files[MATERIALS].identity
    store(root, seed.root_id, identity)
    with subprocess.Popen(['/usr/bin/python3', '-EsB', str(Path(__file__).resolve()), '--reserve'],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          bufsize=0) as child:
        try:
            request = json.dumps([str(root), seed.root_id, identity]).encode() + b'\n'
            require(len(request) <= 4096 and child.stdin.write(request) == len(request), LOCK)
            report['reservation'] = reply(child)
            yield report['reservation'][0] + 350_000_000
            require(child.stdin.write(b'R') == 1, LOCK)
            report['reservation'].extend(reply(child))
            require(child.wait(timeout=2) == 0 and child.stdout.read(1) == b'', LOCK)
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=1)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
                raise CheckFailure(LOCK) from None


def integer(value):
    return type(value) is int and 0 <= value < 2**63


def interval(pair):
    require(type(pair) is list and len(pair) == 2 and all(map(integer, pair))
            and 0 < pair[0] <= pair[1], TIME)
    return pair


def ordered(*spans):
    end = 0
    for span in spans:
        left, right = interval(span)
        require(left >= end, TIME)
        end = right


def geometry(group, pending, saving=False):
    expected = {'undo', 'save', 'check', 'cue'} if pending else {*LABELS, 'cue'}
    if saving:
        expected.remove('check')
    require(type(group) is dict and set(group) == expected, STATE)
    regions = []
    for key, row in group.items():
        require(type(row) is list and len(row) == (4 if key == 'cue' else 6)
                and all(map(integer, row[:4])), STATE)
        if key != 'cue':
            require(all(type(value) is bool for value in row[4:])
                    and all(row[4:]) == (not pending and key in ('check', 'restore')), STATE)
        left, top, right, bottom = pixels.box(row, -6 if key == 'check' else 0)
        for x, y, r, b in regions:
            require(right <= x or left >= r or bottom <= y or top >= b, STATE)
        regions.append((left, top, right, bottom))
    cue = group['cue']
    require(0 <= group['undo'][1] - cue[1] - cue[3] <= 32, STATE)


def timeline(report, scale):
    require(type(report) is dict and set(report) == {'scale', 'client', 'trees', 'events', 'reservation',
            'keys', 'saving', 'frames', 'ready', 'stable', 'lastRead', 'paintReads'} and type(report['scale']) is int
            and report['scale'] == scale and scale in (1, 2), DATA)
    client = report['client']
    require(type(client) is list and all(map(integer, client)) and client[2:] == [960, 480]
            and client[0] <= 320 and client[1] <= 320, OWNER)
    lock = report['reservation']
    require(type(lock) is list and len(lock) == 4 and all(map(integer, lock))
            and lock[3] - lock[0] <= 400_000_000, TIME)
    keys = report['keys']
    require(type(keys) is list and len(keys) == 4 and [item[0] for item in keys] ==
            ['Return-down', 'Return-up', 'Tab-down', 'Tab-up']
            and all(type(item) is list and len(item) == 3 for item in keys), TIME)
    trees = report['trees']
    require(type(trees) is list and len(trees) == 4, TIME)
    frames = report['frames']
    require(type(frames) is list and len(frames) == len(FRAMES), DATA)
    for i, item in enumerate(frames):
        require(type(item) is dict and set(item) == {'group', 'read', 'capture', 'confirmed', 'reference', 'sha256'}
                and type(item['reference']) is list and len(item['reference']) == 4
                and all(map(integer, item['reference'])), DATA)
        geometry(item['group'], not i)
        require(item['group']['check'][:4] == frames[0]['group']['check'][:4]
                and (i < 2 or item['group'] == frames[1]['group']), pixels.SHIFT)
    saving = report['saving']
    require(type(saving) is dict and set(saving) == {'group', 'read', 'capture', 'confirmed'}, DATA)
    geometry(saving['group'], True, True)
    def spans(row):
        return row['read'], row['capture'], row['confirmed']
    ordered(trees[0], report['ready'], lock[:2], keys[0][1:], keys[1][1:], *spans(saving),
            keys[2][1:], keys[3][1:], *spans(frames[0]), report['stable'], report['lastRead'], lock[2:],
            *spans(frames[1]), trees[1], *spans(frames[2]), *spans(frames[3]),
            *spans(frames[4]), *spans(frames[5]), trees[2], *spans(frames[6]), trees[3])
    require(frames[5]['capture'][0] - frames[1]['capture'][1] >= 26 * NS
            and frames[1]['capture'][0] - lock[3] < 12 * NS, TIME)
    paints = report['paintReads']
    require(type(paints) is list and 10 <= len(paints) <= 96 and all(type(p) is list and len(p) == 3
            and type(p[0]) is str and p[0] in ('ready', 'saving', *FRAMES, 'stable') for p in paints), DATA)
    ordered(*(p[1:] for p in paints))
    for name, row in zip(('saving', *FRAMES), (saving, *frames), strict=True):
        captures = [p[1:] for p in paints if p[0] == name]
        require(captures and captures[-1] == row['capture']
                and captures[0][0] >= row['read'][1]
                and (len(captures) == 1 or name in ('saving', *FRAMES[:2])), TIME)
    for name in ('ready', 'stable'):
        require([p[1:] for p in paints if p[0] == name] == [report[name]], TIME)
    events = report['events']
    require(type(events) is list and 1 <= len(events) <= 64, EVENT)
    previous = trees[0][0]
    for event in events:
        require(type(event) is list and len(event) == 4, EVENT)
        received, stamp, kind, gain = event
        require(integer(received) and previous <= received <= trees[2][1]
                and (stamp is None or integer(stamp)) and kind in ('save', 'check', 'other')
                and type(gain) is bool, EVENT)
        previous = received
    require(any(kind == 'check' and gain and keys[2][1] <= received < lock[2]
                for received, _, kind, gain in events), EVENT)
    require(not any((kind == 'check' and not gain) or (kind != 'check' and gain)
                    for received, _, kind, gain in events if received >= frames[0]['read'][0]), EVENT)


def validate(report, folder, scale):
    try:
        timeline(report, scale)
        pixels.verify_images(folder, report['frames'], scale)
    except (OSError, ValueError, TypeError, IndexError, AttributeError, KeyError, OverflowError):
        raise CheckFailure(DATA) from None


def at(address):
    import pyatspi
    node = pyatspi.Registry.getDesktop(0)
    for index in address:
        require(0 <= index < node.childCount, OWNER)
        node = node.getChildAtIndex(index)
    return node


def sibling(node, offset):
    parent = node.parent
    index = node.getIndexInParent()
    require(index >= 0 and parent.getChildAtIndex(index) == node
            and 0 <= index + offset < parent.childCount, OWNER)
    return parent.getChildAtIndex(index + offset)


def current(node):
    import pyatspi
    states = node.getState()
    require(not states.contains(pyatspi.STATE_DEFUNCT), OWNER)
    return {key for key in ('FOCUSED', 'SHOWING', 'VISIBLE', 'ENABLED', 'SENSITIVE')
            if states.contains(getattr(pyatspi, 'STATE_' + key))}


def local_cue(undo, message):
    from installed_desktop_window import get_text
    node = undo
    for _ in range(4):
        if node.getIndexInParent() != 0:
            cue = sibling(node, -1)
            require(cue.getRoleName() == 'paragraph' and message in (cue.name, get_text(cue)), STATE)
            return cue
        node = node.parent
    raise CheckFailure(STATE)


def guidance(cue):
    """Inspect only the four immediately preceding fact items while busy."""
    from installed_desktop_window import get_text
    sections = sibling(cue, -1)
    require(sections.getRoleName() == 'list' and sections.childCount == 4, STATE)
    for i in range(4):
        item = sections.getChildAtIndex(i)
        require(item.getRoleName() == 'list item', STATE)
        for _ in range(4):
            require(0 < item.childCount <= 48, STATE)
            item = item.getChildAtIndex(item.childCount - 1)
            if item.getRoleName() == 'paragraph':
                require('This order is saving. Wait before changing sections.' in (item.name, get_text(item)), STATE)
                break
        else:
            raise CheckFailure(STATE)


class Sampler:
    def __init__(self, root, seed, folder, scale):
        require(scale in (1, 2) and type(scale) is int and folder.is_absolute()
                and folder.parent.resolve(strict=True) == folder.parent, DATA)
        folder.mkdir(mode=0o700)
        self.root, self.seed, self.folder, self.scale = root, seed, folder, scale
        self.report = {'scale': scale, 'events': [], 'trees': [], 'keys': [], 'frames': [], 'paintReads': []}
        self.bad_event = False
        self.check = self.trigger = None
        self.listening = False
        self.images = []

    def event(self, event):
        seen = now()
        try:
            require(event.type == 'object:state-changed:focused' and event.detail1 in (0, 1)
                    and len(self.report['events']) < 64, EVENT)
            node = event.source
            kind = 'save' if node == self.trigger else 'check' if node == self.check else 'other'
            stamp = getattr(event, 'timestamp', None)
            self.report['events'].append([seen, stamp if integer(stamp) else None, kind, bool(event.detail1)])
        except Exception:
            self.bad_event = True

    def flush(self):
        if self.listening:
            from gi.repository import GLib
            context = GLib.MainContext.default()
            for _ in range(4096):
                if not context.pending():
                    break
                context.iteration(False)
            else:
                raise CheckFailure(EVENT)
            require(not self.bad_event, EVENT)

    def alive(self):
        self.window.active()
        require(self.seed.receipt['validUntil'] > time.time() + 1 and self.window.client() == self.client, OWNER)

    def tree(self, focused):
        from installed_desktop_window import BUTTONS, belongs, text_values, in_view
        start = now()
        rows = self.window.snapshot()
        self.flush()
        self.report['trees'].append([start, now()])
        for key in LABELS:
            matches = [row for row in rows if row['role'] in BUTTONS and row['name'] == LABELS[key]]
            if key == 'restore' and focused == 'save':
                require(not matches, STATE)
                continue
            require(len(matches) == 1, OWNER)
            row = matches[0]
            require(('FOCUSED' in row['states']) == (focused == key), STATE)
            if key == focused:
                require({'ENABLED', 'SENSITIVE'} <= row['states'] and in_view(row, self.client), STATE)
                native = at(row['address'])
                require(belongs(native.get_process_id(), self.window.process.pid), OWNER)
                if focused == 'save':
                    self.trigger = native
                    self.pid = native.get_process_id()
                else:
                    require(native == self.check, OWNER)
        require(not any(PROGRESS in text_values(row) or any('unconfirmed' in value.lower()
                        or 'Check this save to recover' in value for value in text_values(row)) for row in rows), STATE)

    def read(self, node, key, focused):
        from installed_desktop_window import BUTTONS
        require(node.get_process_id() == self.pid, OWNER)
        state = current(node)
        require({'VISIBLE', 'SHOWING'} <= state and ('FOCUSED' in state) == focused, STATE)
        rect = node.queryComponent().getExtents(self.coords)
        result = [rect.x - self.client[0], rect.y - self.client[1], rect.width, rect.height]
        if key != 'cue':
            require(node.getRoleName() in BUTTONS and node.name == LABELS[key], OWNER)
            result += ['ENABLED' in state, 'SENSITIVE' in state]
        return result

    def group(self, pending, focus):
        anchor = self.trigger if focus == 'save' else self.check
        names = ('undo', 'save', 'check') if pending else ('undo', 'save', 'restore', 'check')
        members = {key: sibling(anchor, index - names.index(focus)) for index, key in enumerate(names)}
        if self.check is None:
            self.check = members['check']
        require(members['check'] == self.check and (focus != 'save' or members['save'] == self.trigger), OWNER)
        cue = local_cue(members['undo'], PROGRESS if pending else SAVED)
        if focus == 'save':
            guidance(cue)
            del members['check']
        members['cue'] = cue
        group = {key: self.read(node, key, key == focus) for key, node in members.items()}
        geometry(group, pending, focus == 'save')
        return group

    def key(self, name, node, enabled, deadline):
        from installed_desktop_window import input_command
        self.alive()
        key = 'Return' if enabled else 'Tab'
        require(name == key and self.trigger == node and all(self.read(node, 'save', True)[4:]) == enabled
                and now() + 45_000_000 < deadline, TIME)
        try:
            start = now()
            input_command('xdotool', 'keydown', key, reason=STATE)
            self.report['keys'].append([key + '-down', start, now()])
        finally:
            start = now()
            input_command('xdotool', 'keyup', key, reason=STATE)
            self.report['keys'].append([key + '-up', start, now()])

    def take(self, name):
        require(len(self.report['paintReads']) < 96, TIME)
        start = now()
        image = pixels.capture(self.client)
        times = [start, now()]
        self.report['paintReads'].append([name, *times])
        return times, image

    def observe(self, name, deadline):
        pending = name in ('saving', FRAMES[0])
        focus = 'save' if name == 'saving' else 'check'
        self.alive()
        start = now()
        group = self.group(pending, focus)
        observation = {'group': group, 'read': [start, now()]}
        while True:
            require(now() < deadline, TIME)
            times, image = self.take(name)
            # A native state can lead the corresponding paint. Wait only for
            # its positive paint signal, never skip a shifted complete frame.
            if pixels.arrived(image, group, pending, focus):
                break
            require(name in ('saving', *FRAMES[:2]), pixels.PAINT)
            time.sleep(.005)
        observation['capture'] = times
        start = now()
        node = self.trigger if focus == 'save' else self.check
        require(self.read(node, focus, True) == group[focus], STATE)
        self.flush()
        self.alive()
        observation['confirmed'] = [start, now()]
        if name == 'saving':
            pixels.check_paint(image, group, self.scale, True, 'save')
            self.report['saving'] = observation
            return
        if name == FRAMES[0]:
            self.report['stable'], second = self.take('stable')
            for key, rect in group.items():
                area = pixels.box(rect, -6 if key == 'check' else 0)
                require(second.crop(area).tobytes() == image.crop(area).tobytes(), pixels.SHIFT)
            start = now()
            require(self.read(self.check, 'check', True) == group['check'], STATE)
            self.flush()
            self.report['lastRead'] = [start, now()]
            require(now() < deadline, TIME)
        self.report['frames'].append(observation)
        self.images.append(image)

    def wait_state(self, node, expected, deadline):
        while now() < deadline:
            self.flush()
            if expected(current(node)):
                return
            time.sleep(.003)
        raise CheckFailure(TIME)

    def save(self, window):
        import pyatspi
        require(self.trigger is None, STATE)
        self.window = window
        self.coords = pyatspi.DESKTOP_COORDS
        self.client = window.client()
        require(self.client[2:] == pixels.SIZE and self.seed.receipt['validUntil'] > time.time() + 40, OWNER)
        self.report['client'] = list(self.client)
        self.tree('save')
        self.alive()
        kind = 'object:state-changed:focused'
        listener = self.event
        pyatspi.Registry.registerEventListener(listener, kind)
        self.listening = True
        try:
            self.flush()
            ready = self.read(self.trigger, 'save', True)
            self.report['ready'], image = self.take('ready')
            pixels.outline(image, ready)
            pixels.ink(image, ready, self.scale, False)
            require(all(ready[4:]) and ready == self.read(self.trigger, 'save', True), STATE)
            with reservation(self.root, self.seed, self.report) as deadline:
                self.key('Return', self.trigger, True, deadline)
                self.wait_state(self.trigger, lambda s: 'FOCUSED' in s and not {'ENABLED', 'SENSITIVE'} <= s, deadline)
                self.observe('saving', deadline)
                self.key('Tab', self.trigger, False, deadline)
                self.wait_state(self.check, lambda s: 'FOCUSED' in s, deadline)
                self.observe(FRAMES[0], deadline)
            deadline = now() + 12 * NS
            self.wait_state(self.check, lambda s: {'ENABLED', 'SENSITIVE', 'FOCUSED'} <= s, deadline)
            self.observe(FRAMES[1], deadline)
            saved = self.report['frames'][1]['capture'][1]
            self.tree('check')
            for name, delay in zip(FRAMES[2:6], (1, 6, 16, 26), strict=True):
                target = saved + delay * NS
                while now() < target:
                    self.flush()
                    time.sleep(max(0, min(.08, (target - now()) / NS)))
                self.observe(name, target + 5 * NS)
            self.tree('check')
        finally:
            self.listening = False
            pyatspi.Registry.deregisterEventListener(listener, kind)

    def returned(self, window):
        require(self.window is window and len(self.images) == 6 and not self.listening, OWNER)
        self.observe(FRAMES[-1], now() + 4 * NS)
        self.tree('check')
        for name, row, image in zip(FRAMES, self.report['frames'], self.images, strict=True):
            row['sha256'] = pixels.write(self.folder, name, image)
            row['reference'] = pixels.reference(image, row['group'], self.scale)
        self.images.clear()
        validate(self.report, self.folder, self.scale)


if __name__ == '__main__':
    try:
        require(sys.argv[1:] == ['--reserve'], LOCK)
        path, root_id, file_id = json.loads(sys.stdin.buffer.readline(4096))
        reserve(Path(path), tuple(root_id), tuple(file_id), 0, 1)
    except Exception:
        sys.exit(1)
