"""Observe only the installed application's real, parented GTK folder chooser."""

from dataclasses import dataclass
import os
from pathlib import Path
import re
import signal
import stat
import time

import installed_workspace_window as windows


REASONS = frozenset('word-folder-' + stage for stage in (
    'input', 'owner', 'window', 'focus', 'controls', 'bounds', 'destination', 'timeout', 'retirement',
))
VISIBLE = {'VISIBLE', 'SHOWING'}
AVAILABLE = VISIBLE | {'FOCUSABLE', 'ENABLED', 'SENSITIVE'}
PACKET_ID = re.compile(r'[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}')


class FolderFailure(windows.WindowFailure):
    def __init__(self, reason):
        self.reason = reason if reason in REASONS else 'word-folder-window'
        Exception.__init__(self, self.reason)


def require(condition, stage):
    if not condition:
        raise FolderFailure('word-folder-' + stage)


def call(*args, stage):
    try:
        return windows.command(*args, reason='window-identity')
    except windows.WindowFailure:
        raise FolderFailure('word-folder-' + stage) from None


def folder_witness(folder, home):
    require(isinstance(folder, Path) and home.is_absolute() and folder.is_absolute()
            and folder != home and folder.is_relative_to(home)
            and '..' not in folder.parts and re.fullmatch(r'/[A-Za-z0-9/_.-]{1,239}', str(folder)), 'destination')
    uid = os.geteuid()
    witnessed = []
    for path in [*reversed(folder.parents), folder]:
        try:
            info = path.lstat()
        except OSError:
            raise FolderFailure('word-folder-destination') from None
        mode = stat.S_IMODE(info.st_mode)
        require(stat.S_ISDIR(info.st_mode) and info.st_uid in (0, uid)
                and (mode & 0o022 == 0 or mode & stat.S_ISVTX), 'destination')
        if path.is_relative_to(home):
            require(info.st_uid == uid and mode & 0o022 == 0, 'destination')
        if path == folder:
            require(mode == 0o700, 'destination')
        witnessed.append((info.st_dev, info.st_ino, info.st_uid, info.st_gid, mode))
    return tuple(witnessed)


def focus_xid(xid):
    for query in ('getactivewindow', 'getwindowfocus'):
        value = call('xdotool', query, stage='focus').strip()
        require(value.isdecimal() and len(value) <= 12 and int(value) == int(xid, 16), 'focus')


def owned(window):
    try:
        verified = window.owned_windows()
        current = windows.window_rows()
        require(set(verified) == set(current), 'owner')
        return frozenset(verified)
    except windows.WindowFailure as error:
        if isinstance(error, FolderFailure):
            raise
        raise FolderFailure('word-folder-owner') from None


def pin_main(window):
    main = (window.window, window.process.pid, window.title)
    require(main[2] == 'Kareero' and owned(window) == {main}, 'window')
    focus_xid(main[0])
    require(owned(window) == {main}, 'window')
    return main


def unique(items, stage):
    items = list(items)
    require(len(items) == 1, stage)
    return items[0]


@dataclass(frozen=True)
class Dialog:
    identity: tuple
    focus: dict
    cancel: dict
    accept: dict


def inspect_dialog(rows, title, accept, owner, viewport):
    application = unique((row for row in rows if row['role'] == 'application'), 'owner')
    require(application['pid'] == owner and application['parent'] is None, 'owner')
    frames = [row for row in rows if row['role'] in windows.WINDOW_ROLES and VISIBLE <= row['states']]
    require(len(frames) == 2, 'window')
    main = unique((row for row in frames if row['name'] == 'Kareero' and row['native_role'] in ('frame', 'window')), 'window')
    dialog = unique((row for row in frames if row['name'] == title and row['native_role'] == 'dialog'), 'window')
    require(all(row['pid'] == owner and row['parent'] == row['actual_parent'] == application['id']
                for row in (main, dialog)), 'owner')
    require(windows.in_view(dialog, viewport), 'bounds')
    try:
        scope = windows.scoped_rows(rows, dialog, 'dialog-window')
    except windows.WindowFailure:
        raise FolderFailure('word-folder-controls') from None
    require(all(row['pid'] == owner for row in scope), 'owner')
    buttons = [row for row in scope if row['native_role'] in windows.BUTTON_ROLES and VISIBLE <= row['states']]

    def button(name):
        match = unique((row for row in buttons if name in (row['name'], row['text'])), 'controls')
        require(windows.exact(match, name), 'controls')
        require(windows.in_view(match, viewport), 'bounds')
        return match

    cancel, confirm = button('Cancel'), button(accept)
    require(AVAILABLE <= cancel['states'] and 'FOCUSABLE' in confirm['states'], 'controls')
    focus = unique((row for row in rows if 'FOCUSED' in row['states'] and 'FOCUSABLE' in row['states']), 'focus')
    require(focus in scope and AVAILABLE <= focus['states'] and windows.in_view(focus, viewport), 'focus')
    return Dialog((application['id'], main['id'], dialog['id'], cancel['id'], confirm['id']), focus, cancel, confirm)


def dialog_view(xid):
    text = call('xwininfo', '-id', xid, stage='bounds')
    matches = tuple(re.search(pattern, text) for pattern in (
        r'Absolute upper-left X:\s+(-?\d+)', r'Absolute upper-left Y:\s+(-?\d+)',
        r'Width:\s+(\d+)', r'Height:\s+(\d+)',
    ))
    require(all(matches) and 'Map State: IsViewable' in text, 'bounds')
    viewport = tuple(int(match[1]) for match in matches)
    require(viewport[2] > 0 and viewport[3] > 0, 'bounds')
    return viewport


def transient(dialog, main):
    props = call('xprop', '-id', dialog, 'WM_TRANSIENT_FOR', '_NET_WM_WINDOW_TYPE', '_NET_WM_STATE', stage='window')
    parents = re.findall(r'^WM_TRANSIENT_FOR\(WINDOW\): window id # (0x[0-9a-fA-F]+)$', props, re.M)
    kinds = re.findall(r'^_NET_WM_WINDOW_TYPE\(ATOM\) = (.+)$', props, re.M)
    states = re.findall(r'^_NET_WM_STATE\(ATOM\) = (.+)$', props, re.M)
    require(len(parents) == len(kinds) == len(states) == 1 and int(parents[0], 16) == int(main, 16)
            and kinds[0] == '_NET_WM_WINDOW_TYPE_DIALOG' and '_NET_WM_STATE_MODAL' in states[0].split(', '), 'window')


def read_tree(owner, seconds):
    def timeout(_signum, _frame):
        raise FolderFailure('word-folder-timeout')

    require(seconds > 0 and signal.getitimer(signal.ITIMER_REAL) == (0.0, 0.0), 'timeout')
    previous = signal.signal(signal.SIGALRM, timeout)
    try:
        signal.setitimer(signal.ITIMER_REAL, min(seconds, 5))
        return windows.accessible_rows(owner, today=True, interactive=True)
    except windows.WindowFailure as error:
        if isinstance(error, FolderFailure):
            raise
        raise FolderFailure('word-folder-controls') from None
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)


class Chooser:
    def __init__(self, window, title, accept):
        self.window, self.title, self.accept = window, title, accept
        self.main = (window.window, window.process.pid, window.title)
        self.modal = self.identity = None
        self.deadline = time.monotonic() + 30

    def live(self):
        require(time.monotonic() < self.deadline, 'timeout')
        require((self.window.window, self.window.process.pid, self.window.title) == self.main and
                self.main[2] == 'Kareero', 'window')
        current = owned(self.window)
        require(self.main in current and len(current) <= 2, 'window')
        return current

    def proof(self):
        require(self.modal is not None and self.live() == {self.main, self.modal}, 'window')
        xid, owner, title = self.modal
        require(owner == self.main[1] and title == self.title, 'owner')
        transient(xid, self.main[0])
        focus_xid(xid)
        view = dialog_view(xid)
        rows = read_tree(owner, self.deadline - time.monotonic())
        proof = inspect_dialog(rows, self.title, self.accept, owner, view)
        require(self.identity is None or self.identity == proof.identity, 'window')
        self.identity = proof.identity
        require(self.live() == {self.main, self.modal}, 'window')
        transient(xid, self.main[0])
        focus_xid(xid)
        require(dialog_view(xid) == view, 'bounds')
        require(time.monotonic() < self.deadline, 'timeout')
        return proof

    def wait_open(self):
        for _ in range(25):
            current = self.live()
            if current != {self.main}:
                self.modal = unique(current - {self.main}, 'window')
                return self.proof()
            time.sleep(.10)
        raise FolderFailure('word-folder-timeout')

    def key(self, key, verify):
        require(key in ('ctrl+l', 'ctrl+a'), 'input')
        verify(self.proof())
        call('xdotool', 'key', '--clearmodifiers', key, stage='input')

    def type_path(self, text, verify):
        verify(self.proof())
        call('xdotool', 'type', '--clearmodifiers', '--delay', '8', text, stage='input')

    def click(self, button, verify):
        def target():
            proof = self.proof()
            verify(proof)
            control = button(proof)
            require(AVAILABLE <= control['states'], 'controls')
            return control['id'], control['rect']

        key, rect = target()
        x, y = rect[0] + rect[2] // 2, rect[1] + rect[3] // 2
        call('xdotool', 'mousemove', '--sync', str(x), str(y), stage='input')
        require(target() == (key, rect), 'bounds')
        pointer = call('xdotool', 'getmouselocation', '--shell', stage='input').splitlines()
        require(f'X={x}' in pointer and f'Y={y}' in pointer, 'input')
        require(self.live() == {self.main, self.modal}, 'window')
        focus_xid(self.modal[0])
        require(time.monotonic() < self.deadline, 'timeout')
        call('xdotool', 'click', '1', stage='input')

    def wait_closed(self):
        for _ in range(25):
            current = self.live()
            if current == {self.main}:
                require(pin_main(self.window) == self.main, 'retirement')
                rows = read_tree(self.main[1], self.deadline - time.monotonic())
                require(not any(row['native_role'] == 'dialog' and VISIBLE <= row['states'] for row in rows), 'retirement')
                require(pin_main(self.window) == self.main, 'retirement')
                return
            require(current == {self.main, self.modal}, 'retirement')
            transient(self.modal[0], self.main[0])
            time.sleep(.10)
        raise FolderFailure('word-folder-retirement')


def choose_folder(window, action, packet_id, filename, folder):
    require(action in ('cancel', 'save', 'check') and isinstance(packet_id, str)
            and PACKET_ID.fullmatch(packet_id) and filename == 'CV variant.docx', 'input')
    home = Path.home()
    expected = folder_witness(folder, home)
    verb = 'Check' if action == 'check' else 'Save'
    dialog = Chooser(window, f'{verb} {filename} in Kareero application {packet_id}', f'{verb} here')
    original = dialog.wait_open()

    def location(proof, address=None):
        require(proof.focus['native_role'] in ('entry', 'text') and 'EDITABLE' in proof.focus['states']
                and proof.focus['name'] in ('Location:', 'Location'), 'controls')
        if address is not None:
            require(proof.focus['text'] == address, 'destination')

    def destination(proof):
        require(folder_witness(folder, home) == expected, 'destination')
        if action != 'cancel':
            current_location(proof, str(folder))

    if action == 'cancel':
        dialog.click(lambda proof: proof.cancel, destination)
    else:
        dialog.key('ctrl+l', lambda proof: require(proof.focus['id'] == original.focus['id'], 'focus'))
        entry_id = dialog.proof().focus['id']

        def current_location(proof, address=None):
            require(proof.focus['id'] == entry_id, 'focus')
            location(proof, address)

        dialog.key('ctrl+a', current_location)
        dialog.type_path(str(folder), current_location)
        dialog.click(lambda proof: proof.accept, destination)
    dialog.wait_closed()
