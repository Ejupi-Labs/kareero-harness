"""Measure only the accessibility structure of one fixed synthetic WebKit list."""

import json
import os
from pathlib import Path
import pwd
import re
import select
import signal
import stat
import subprocess
import sys
import time


SCHEMA = 'synthetic-list-v1'
LIMIT = 16384
SCRIPT = Path(__file__)
TITLE = 'Synthetic paragraph ruler'
LABEL = 'Text in the saved Plain file'
WORDS = ('Alpha', 'Beta', 'Beta', 'Beta', 'Gamma')
STYLE = """.saved-cv-pair-text { max-inline-size: 72ch; user-select: text; }
.saved-cv-pair-text li > p { margin: 0; min-block-size: 1lh; white-space: pre-wrap; unicode-bidi: plaintext; }"""
PAGE = ('<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'">'
        f'<title>Synthetic list</title><style>{STYLE}</style><ol class="saved-cv-pair-text" aria-label="{LABEL}">'
        + ''.join(f'<li><p dir="auto">{word}</p></li>' for word in WORDS) + '</ol></html>')

TOKENS = {
    'Alpha': 'A', 'Beta': 'B', 'Gamma': 'G', **{str(i): str(i) for i in range(1, 6)},
    '.': 'dot', ')': 'close', '(': 'open', ':': 'colon', '\ufffc': 'object',
    ' ': 'space', '\t': 'tab', '\n': 'lf', '\r': 'cr', '\u00a0': 'nbsp', '\u202f': 'nnbsp',
    '\u2009': 'thin', '\u2028': 'line', '\u2029': 'paragraph', '\u200e': 'lrm', '\u200f': 'rlm',
    '\u202a': 'lre', '\u202b': 'rle', '\u202c': 'pdf', '\u202d': 'lro', '\u202e': 'rlo',
    '\u2066': 'lri', '\u2067': 'rli', '\u2068': 'fsi', '\u2069': 'pdi', '\u061c': 'alm',
}
DECODE = {value: key for key, value in TOKENS.items()}
MARKERS = {'list marker', 'list item marker', 'static', 'text'}
REASONS = {'admission', 'session', 'loading', 'ownership', 'structure', 'unknown', 'limit',
           'unstable', 'reader', 'timeout', 'retirement', 'receipt', 'cleanup'}


class Refusal(Exception):
    pass


def require(condition, reason='structure'):
    if not condition:
        raise Refusal(reason)


def tokens(value):
    require(type(value) is str and len(value) <= 80, 'limit')
    result = []
    while value:
        key = next((name for name in TOKENS if value.startswith(name)), None)
        require(key is not None, 'unknown')
        result.append(TOKENS[key])
        value = value[len(key):]
    return result


def representation(value):
    # Same normalization as installed_desktop_window.normalize, retaining the raw tokens too.
    return [tokens(value), tokens(' '.join(value.split()))]


def checked_value(pair):
    require(type(pair) is list and len(pair) == 2 and all(type(part) is list and len(part) <= 80 for part in pair))
    require(all(type(token) is str and token in DECODE for part in pair for token in part), 'unknown')
    require(pair == representation(''.join(DECODE[token] for token in pair[0])))
    return pair[1]


def validate_positions(positions):
    # A row contains relative depth, role, name and Text. Only missing Text uses null.
    require(type(positions) is list and len(positions) == len(WORDS))
    for rows, word in zip(positions, WORDS):
        require(type(rows) is list and 2 <= len(rows) <= 7)
        paragraph = False
        for index, row in enumerate(rows):
            require(type(row) is list and len(row) == 4)
            depth, role, name, text = row
            require(type(depth) is int and type(role) is str)
            values = [checked_value(name)]
            if text is not None:
                values.append(checked_value(text))
            if index == 0:
                require(depth == 1 and role == 'list item')
            elif not paragraph and index == 1 and role in MARKERS:
                require(depth == 2)
            elif not paragraph:
                require(depth == 2 and role == 'paragraph')
                paragraph = True
            else:
                require(depth == rows[index - 1][0] + 1 and role in ('text', 'static'))
        require(paragraph and [part for part in values if part] and
                all(part == [TOKENS[word]] for part in values if part))


def observed(positions):
    validate_positions(positions)
    return dict(schema=SCHEMA, outcome='OBSERVED', positions=positions)


def refused(reason):
    return dict(schema=SCHEMA, outcome='INCOMPLETE', reason=reason if reason in REASONS else 'reader')


def encode(data):
    raw = (json.dumps(data, sort_keys=True, separators=(',', ':')) + '\n').encode('ascii')
    require(len(raw) <= LIMIT, 'limit')
    return raw


def validate(raw, code):
    require(type(raw) is bytes and 0 < len(raw) <= LIMIT and type(code) is int and code in (0, 1), 'receipt')
    try:
        value = json.loads(raw)
    except (ValueError, RecursionError):
        raise Refusal('receipt') from None
    payload = 'positions' if code == 0 else 'reason'
    require(type(value) is dict and set(value) == {'schema', 'outcome', payload}, 'receipt')
    if code == 1:
        require(type(value['reason']) is str and value['reason'] in REASONS, 'receipt')
    expected = observed(value['positions']) if code == 0 else refused(value['reason'])
    require(raw == encode(expected), 'receipt')
    return expected


def summarize(path, code):
    if code == '97':
        return refused('cleanup')
    try:
        require(code in ('0', '1'))
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
            info = os.fstat(stream.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_uid == os.geteuid()
                    and stat.S_IMODE(info.st_mode) == 0o600 and 0 < info.st_size <= LIMIT)
            raw = stream.read(LIMIT + 1)
            require(len(raw) == info.st_size and os.path.samestat(info, path.lstat()))
        return validate(raw, int(code))
    except Exception:
        return refused('receipt')


def admission():
    uid, gid = os.geteuid(), os.getegid()
    home = Path(os.environ['HOME'])
    account = pwd.getpwuid(uid)
    stage = home.parent
    require(uid == os.getuid() != 0 and gid == account.pw_gid == os.getgid() != 0 and
            account.pw_name == 'kareero-list-check' and account.pw_shell == '/usr/sbin/nologin'
            and home == Path(account.pw_dir) == Path.cwd() == stage / 'home'
            and re.fullmatch(r'/var/lib/kareero-list\.[a-zA-Z0-9]{10}', str(stage))
            and SCRIPT == stage / 'synthetic_list.py' and SCRIPT.resolve() == SCRIPT, 'admission')
    for path, owner, mode in ((stage, 0, 0o750), (SCRIPT, 0, 0o440), (home, uid, 0o700),
                              (home / '.local', uid, 0o700),
                              *((home / folder, uid, 0o700) for folder in ('config', 'cache', 'runtime', 'state', '.local/share'))):
        info = path.lstat()
        require((stat.S_ISREG(info.st_mode) and info.st_nlink == 1 if path == SCRIPT else stat.S_ISDIR(info.st_mode))
                and info.st_uid == owner and info.st_gid == gid and stat.S_IMODE(info.st_mode) == mode, 'admission')
    for key, folder in (('CONFIG_HOME', 'config'), ('CACHE_HOME', 'cache'), ('RUNTIME_DIR', 'runtime'),
                        ('DATA_HOME', '.local/share'), ('STATE_HOME', 'state')):
        require(os.environ['XDG_' + key] == str(home / folder), 'admission')
    require(os.environ['GDK_BACKEND'] == 'x11' and os.environ['LANG'] == 'C.UTF-8'
            and not any(name in os.environ for name in ('WAYLAND_DISPLAY', 'DBUS_SYSTEM_BUS_ADDRESS', 'AT_SPI_BUS_ADDRESS'))
            and [line.split(':', 1)[0].strip() for line in Path('/proc/net/dev').read_text().splitlines()[2:]] == ['lo'],
            'admission')


def session():
    display = os.environ.get('DISPLAY', '')
    require(re.fullmatch(r':[0-9]+', display) and
            os.environ.get('DBUS_SESSION_BUS_ADDRESS', '').startswith(('unix:path=/tmp/', 'unix:abstract=/tmp/')),
            'session')
    auth = Path(os.environ['XAUTHORITY']).lstat()
    require(stat.S_ISREG(auth.st_mode) and auth.st_uid == os.getuid()
            and stat.S_IMODE(auth.st_mode) == 0o600 and auth.st_size > 0, 'session')


def show():
    import gi
    gi.require_version('Gtk', '3.0')
    gi.require_version('WebKit2', '4.1')
    from gi.repository import Gdk, GLib, Gtk, WebKit2
    require(Gtk.init_check([])[0] and Gdk.Display.get_default().get_name() == os.environ['DISPLAY'], 'session')
    view = WebKit2.WebView.new_with_context(WebKit2.WebContext.new_ephemeral())
    view.get_settings().set_enable_javascript(False)
    window = Gtk.Window()
    window.set_title(TITLE)
    window.set_default_size(960, 700)
    window.add(view)
    ready = False
    finished = False

    def loaded(web, event):
        nonlocal ready
        if event == WebKit2.LoadEvent.FINISHED:
            if ready or web.get_uri() != 'about:blank' or not window.get_mapped():
                Gtk.main_quit()
                return
            ready = True
            os.write(1, b'R')

    def retire(*_):
        nonlocal finished
        finished = ready and os.read(0, 1) == b'Q'
        Gtk.main_quit()
        return False

    GLib.io_add_watch(0, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, retire)
    GLib.timeout_add_seconds(25, Gtk.main_quit)
    view.connect('load-changed', loaded)
    window.show_all()
    view.load_html(PAGE, None)
    Gtk.main()
    window.destroy()
    require(finished, 'retirement')


def owner(pid, root):
    for _ in range(24):
        require(pid > 1, 'ownership')
        proc = Path('/proc') / str(pid)
        require(proc.stat().st_uid == os.getuid(), 'ownership')
        if pid == root:
            return
        pid = int((proc / 'stat').read_text().rsplit(')', 1)[1].split()[1])
    raise Refusal('ownership')


def read_text(node):
    try:
        interface = node.queryText()
    except NotImplementedError:
        return None
    count = interface.characterCount
    require(0 <= count <= 80, 'limit')
    return representation(interface.getText(0, count))


def snapshot(at, desktop, pid):
    seen = set()
    identities = []
    positions = []
    found = False

    def children(node):
        node.clear_cache()
        count = node.childCount
        require(0 <= count <= 16, 'limit')
        return [node.getChildAtIndex(i) for i in range(count)]

    def walk(node, depth, relative=None):
        nonlocal found
        require(depth <= 12 and len(seen) < 60, 'limit')
        require(node not in seen, 'ownership')
        seen.add(node)
        edges = children(node)
        process = node.get_process_id()
        owner(process, pid)
        state = node.getState()
        require(not state.contains(at.STATE_DEFUNCT), 'ownership')
        role = node.getRoleName()
        require(depth == 0 or role not in ('frame', 'window', 'dialog'), 'ownership')
        identities.append((node, process, role))
        if role == 'list':
            require(not found and node.name == LABEL and len(edges) == 5, 'ownership')
            found = True
            relative = 0
        if relative is not None:
            require(state.contains(at.STATE_VISIBLE) and not state.contains(at.STATE_EDITABLE), 'ownership')
            if relative:
                if relative == 1:
                    positions.append([])
                require(role in MARKERS | {'paragraph', 'list item'}, 'structure')
                positions[-1].append([relative, role, representation(node.name or ''), read_text(node)])
        for child in edges:
            if relative is not None:
                child.clear_cache()
                require(child.parent == node, 'ownership')
            walk(child, depth + 1, None if relative is None else relative + 1)

    frames = []
    for app in children(desktop):
        for frame in children(app):
            frame.clear_cache()
            if frame.getRoleName() in ('frame', 'window', 'dialog'):
                require(app.get_process_id() == frame.get_process_id() == pid and frame.parent == app
                        and frame.getRoleName() == 'frame' and frame.name == TITLE, 'ownership')
                frames.append(frame)
    if not frames:
        return None
    require(len(frames) == 1, 'ownership')
    walk(frames[0], 0)
    if not found:
        return None
    return identities, observed(positions)


def stable(sample):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        first = sample()
        time.sleep(.15)
        if first is not None:
            require(first == sample(), 'unstable')
            require(time.monotonic() < deadline, 'timeout')
            return first[1]
    raise Refusal('timeout')


def measure():
    bus = ['/usr/bin/gdbus', 'call', '--session', '--timeout', '4', '--dest', 'org.a11y.Bus',
           '--object-path', '/org/a11y/bus', '--method']
    subprocess.run([*bus, 'org.freedesktop.DBus.Properties.Set', 'org.a11y.Status', 'IsEnabled', '<true>'],
                   check=True, stdout=subprocess.DEVNULL, timeout=5)
    address = subprocess.check_output([*bus, 'org.a11y.Bus.GetAddress'], timeout=5)
    require(len(address) < 512 and address.startswith((b"('unix:path=/tmp/", b"('unix:abstract=/tmp/",
            b"('unix:path=" + os.fsencode(os.environ['XDG_RUNTIME_DIR']) + b'/')), 'session')
    import pyatspi
    desktop = pyatspi.Registry.getDesktop(0)
    with subprocess.Popen([sys.executable, '-EsB', str(SCRIPT), 'view'],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        try:
            require(select.select([child.stdout], [], [], 10)[0] and child.stdout.read(1) == b'R', 'loading')

            def sample():
                require(child.poll() is None, 'ownership')
                result = snapshot(pyatspi, desktop, child.pid)
                require(child.poll() is None, 'ownership')
                return result

            result = stable(sample)
            tail, _ = child.communicate(b'Q', timeout=4)
            require(not tail and child.returncode == 0, 'retirement')
            return result
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=3)


def observe():
    require(not any(key in os.environ for key in ('DISPLAY', 'XAUTHORITY', 'DBUS_SESSION_BUS_ADDRESS')), 'admission')
    env = {key: value for key, value in os.environ.items() if key in (
        'HOME', 'LANG', 'GDK_BACKEND', 'XDG_CACHE_HOME', 'XDG_CONFIG_HOME', 'XDG_RUNTIME_DIR',
        'XDG_DATA_HOME', 'XDG_STATE_HOME')}
    env.update(PATH='/usr/bin:/bin', GTK_MODULES='atk-bridge', GSETTINGS_BACKEND='memory',
               GIO_USE_VFS='local', LIBGL_ALWAYS_SOFTWARE='1', WEBKIT_DISABLE_DMABUF_RENDERER='1')
    command = ['/usr/bin/xvfb-run', '-a', '-s', '-screen 0 960x700x24 -nolisten tcp',
               '/usr/bin/dbus-run-session', '--', sys.executable, '-EsB', str(SCRIPT), 'measure']
    path = Path(env['XDG_RUNTIME_DIR']) / 'list-observation.json'
    require(not os.path.lexists(path), 'admission')
    with subprocess.Popen(command, env=env, start_new_session=True, stdin=subprocess.DEVNULL,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as child:
        try:
            code = child.wait(timeout=45)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            raise Refusal('timeout') from None
    return summarize(path, str(code))


def record_measurement(runtime):
    # Xvfb and bus services may write their own startup lines. Keep them out of the receipt.
    path = runtime / 'list-observation.json'
    with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_WRONLY, 0o600), 'wb') as stream:
        try:
            result = measure()
        except Exception as error:
            result = refused(str(error) if isinstance(error, Refusal) else 'reader')
        stream.write(encode(result))
    return result


def main(args):
    if len(args) == 3 and args[0] == 'summarize':
        return summarize(Path(args[1]), args[2])
    require(args in (['observe'], ['measure'], ['view']), 'admission')
    admission()
    if args == ['observe']:
        return observe()
    session()
    if args == ['view']:
        show()
        return None
    return record_measurement(Path(os.environ['XDG_RUNTIME_DIR']))


if __name__ == '__main__':
    try:
        receipt = main(sys.argv[1:])
        if receipt is None:
            sys.exit(0)
        raw = encode(receipt)
    except Exception as error:
        receipt = refused(str(error) if isinstance(error, Refusal) else 'reader')
        raw = encode(receipt)
    sys.stdout.buffer.write(raw)
    sys.exit(0 if receipt['outcome'] == 'OBSERVED' else 1)
