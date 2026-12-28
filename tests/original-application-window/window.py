"""Private GTK3 and WebKitGTK toolbar-independent renderer observer."""
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time
from urllib.parse import urlsplit

from inventory import SUBJECTS
import visit as journey

APP = Path('/visit/app')
RESULT = Path('/visit/result')
ORIGIN = 'kareero-review://application'
START = ORIGIN + '/index.html'
ASSET_TYPES = {
    '.html': 'text/html', '.js': 'application/javascript', '.css': 'text/css',
    '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp',
    '.woff': 'font/woff', '.woff2': 'font/woff2', '.ico': 'image/x-icon',
}
MAX_ASSET = 16 * 1024 * 1024
SIZES = {'light': (600, 480), 'doubled-dark': (600, 480)}
LOAD_PHASES = ('load-entered', 'load-returned', 'load-first-asset',
               'load-asset-then-return', 'load-returned-then-asset')
PHASES = ('startup', 'load-renderer', *LOAD_PHASES, *journey.PHASES, 'finished')
FEEDBACK_FRAMES = ('pending', 'failed', 'retry-pending', 'approved', 'moving', 'moved-pending',
                   'moved', 'closing', 'closing-pending')
ACTION_FRAMES = set(journey.FRAMES) - journey.READING.keys()
GEOMETRY_PHASES = {
    'geometry-measurement': journey.PHASES,
    'geometry-focus-evidence': journey.FRAMES,
    'geometry-context': journey.FRAMES,
    'geometry-overflow': journey.FRAMES,
    'geometry-reading-clip': journey.READING.keys(),
    'geometry-reading-hit': journey.READING.keys(),
    'geometry-feedback-clip': FEEDBACK_FRAMES,
    'geometry-feedback-hit': FEEDBACK_FRAMES,
    'geometry-control-box': ACTION_FRAMES,
    'geometry-control-text': ACTION_FRAMES - {'draft', 'retained', 'continued'},
    'geometry-control-hit': ACTION_FRAMES,
    'geometry-focus-visible': ACTION_FRAMES,
    'geometry-outline-missing': ACTION_FRAMES - {'applications'},
    'geometry-outline-clip': ACTION_FRAMES - {'applications'},
    'geometry-application-row': ('applications',),
    'geometry-separation': (*FEEDBACK_FRAMES, 'retry', 'earlier', 'earlier-return', 'later', 'sent-return',
                            'cv-open', 'letter-open', 'close'),
}
REASONS = ('pending', 'success', 'environment', 'sandbox', 'settings', 'gtk', 'assets', 'load',
           'web-process-terminated', 'ownership', 'javascript', 'input', 'export', 'document', 'route',
           'content', 'release', 'target', 'ledger', 'focus-order', 'geometry', 'snapshot-image',
           'missing-focus', 'gesture-limit', 'preflight-changed', *journey.NOTE_FAILURES,
           'snapshot-viewport-changed', 'unexpected', *journey.REVERSE_REASONS, *GEOMETRY_PHASES)
REASON_PHASES = {
    'success': ('finished',), 'gtk': ('load-renderer',), 'route': journey.PHASES,
    'focus-order': journey.PHASES, 'snapshot-image': journey.FRAMES,
    'snapshot-viewport-changed': journey.FRAMES,
    **{reason: tuple(name for name in journey.FRAMES if journey.PLAN[name] or name in journey.READING)
       for reason in ('missing-focus', 'gesture-limit', 'preflight-changed')},
    **{reason: journey.RETURN_PHASES for reason in journey.REVERSE_REASONS},
    **{reason: ('retained', 'continued') if reason.endswith('-unverified') else ('continued',)
       for reason in journey.NOTE_FAILURES},
    **GEOMETRY_PHASES,
}

class Refused(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise Refused(reason)


def asset_path(uri):
    value = urlsplit(uri)
    require(value.scheme == 'kareero-review' and value.netloc == 'application'
            and not value.query and not value.fragment, 'assets')
    if value.path == '/index.html':
        return 'index.html'
    require(re.fullmatch(r'/assets/[A-Za-z0-9][A-Za-z0-9_.-]{0,127}', value.path) is not None
            and Path(value.path).suffix in ASSET_TYPES and Path(value.path).suffix != '.html', 'assets')
    return value.path[1:]


def open_leaf(parent, name, flags):
    return os.open(name, flags | os.O_CLOEXEC | os.O_NOFOLLOW, dir_fd=parent)


def asset_bytes(root_fd, relative):
    parent = root_fd
    if '/' in relative:
        parent = open_leaf(root_fd, 'assets', os.O_RDONLY | os.O_DIRECTORY)
    try:
        fd = open_leaf(parent, relative.rsplit('/', 1)[-1], os.O_RDONLY | os.O_NONBLOCK)
        with os.fdopen(fd, 'rb') as file:
            original = os.fstat(file.fileno())
            require(stat.S_ISREG(original.st_mode) and original.st_nlink == 1
                    and 0 < original.st_size <= MAX_ASSET, 'assets')
            value = file.read(MAX_ASSET + 1)
            final = os.fstat(file.fileno())
        at_name = os.stat(relative.rsplit('/', 1)[-1], dir_fd=parent, follow_symlinks=False)
        require(len(value) == original.st_size and asset_identity(original) == asset_identity(final)
                == asset_identity(at_name), 'assets')
        return value
    finally:
        if parent != root_fd:
            os.close(parent)


def asset_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_nlink, info.st_size,
            info.st_ctime_ns, info.st_mtime_ns)


def json_line(value):
    return (json.dumps(value, separators=(',', ':'), allow_nan=False) + '\n').encode('ascii')


class Output:
    def __init__(self, scope):
        self.fd = os.open(RESULT, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        self.frames = journey.SCOPES[scope]
        self.names = set()
        self.last_phase = None
        self.last_reason = None

    def status(self, phase, reason):
        require(phase in PHASES and reason in REASONS, 'unexpected')
        fd = open_leaf(self.fd, 'status', os.O_WRONLY | os.O_NONBLOCK)
        with os.fdopen(fd, 'wb') as file:
            item = os.fstat(file.fileno())
            require(stat.S_ISREG(item.st_mode) and item.st_nlink == 1 and item.st_uid == os.getuid(), 'export')
            file.truncate(0)
            file.write(json_line({'phase': phase, 'reason': reason}))
        self.last_phase = phase
        self.last_reason = reason

    def put(self, name, data):
        require(name in ('result.json', *(f'{name}.png' for name in self.frames))
                and name not in self.names and type(data) is bytes and 0 < len(data) <= MAX_ASSET, 'export')
        fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                     0o640, dir_fd=self.fd)
        with os.fdopen(fd, 'wb') as file:
            file.write(data)
        self.names.add(name)

    def close(self):
        os.close(self.fd)


SYSTEM_LEAVES = ('block', 'bus', 'class', 'dev', 'devices')


def private_mounts(records):
    # Only the detached visit root and a second empty, sealed tmpfs are eligible.
    seen = set()
    for line in records.splitlines():
        left, separator, right = line.partition(' - ')
        fields, device = left.split(), right.split()
        require(separator and len(fields) >= 6 and len(device) == 3, 'sandbox')
        path = fields[4]
        require(not path.startswith('/sys/') and path not in ('/dev', '/dev/tty'), 'sandbox')
        if path not in ('/', '/sys'):
            continue
        required = {'ro', 'nosuid', 'nodev', 'noexec'} if path == '/sys' else {'rw', 'nosuid', 'nodev'}
        require(path not in seen and fields[3] == '/' and device[:2] == ['tmpfs', 'tmpfs']
                and required <= set(fields[5].split(',')), 'sandbox')
        seen.add(path)
    require(seen == {'/', '/sys'}, 'sandbox')


def detached_display(task, descriptors):
    # The comm field can contain spaces and closing parentheses.
    name, separator, tail = task.rpartition(') ')
    fields = tail.split()
    require(separator and name.startswith(str(os.getpid()) + ' (') and len(fields) >= 5
            and fields[4] == '0' and not any(descriptors), 'sandbox')


def sealed_terminal(root, node, accessible):
    require(node.st_mode == stat.S_IFCHR and node.st_rdev == os.makedev(5, 0)
            and node.st_dev == root.st_dev and node.st_nlink == 1
            and node.st_uid == node.st_gid == 0 and not accessible, 'sandbox')


def empty_system(system):
    parent = system.lstat()
    require(set(os.listdir(system)) == set(SYSTEM_LEAVES), 'sandbox')
    for path in (system, *(system / name for name in SYSTEM_LEAVES)):
        info = path.lstat()
        require(info.st_mode == stat.S_IFDIR | 0o555 and info.st_uid == info.st_gid == 0
                and info.st_dev == parent.st_dev and (path == system or not os.listdir(path)), 'sandbox')


def renderer_filesystems():
    require(os.getuid() == os.geteuid() == os.getgid() == os.getegid() == 61004
            and not os.getgroups(), 'sandbox')
    private_mounts(Path('/proc/self/mountinfo').read_text(encoding='ascii'))
    detached_display(Path('/proc/self/stat').read_text(encoding='ascii'),
                     [os.isatty(int(fd)) for fd in os.listdir('/proc/self/fd')])
    sealed_terminal(os.lstat('/'), os.lstat('/dev/tty'),
                    os.access('/dev/tty', os.R_OK) or os.access('/dev/tty', os.W_OK))
    empty_system(Path('/sys'))


def sandbox_probe():
    renderer_filesystems()
    command = ['/usr/bin/bwrap', '--unshare-user', '--unshare-pid', '--unshare-net', '--unshare-ipc',
               '--unshare-uts', '--new-session', '--die-with-parent', '--ro-bind', '/usr', '/usr',
               '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64', '--dev', '/dev',
               '--proc', '/proc']
    for name in SYSTEM_LEAVES:
        path = '/sys/' + name
        command.extend(('--ro-bind', path, path))
    subprocess.run([*command, '--', '/usr/bin/true'], check=True, timeout=4, close_fds=True,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                   env={'PATH': '/usr/bin', 'LC_ALL': 'C'}, cwd='/')
    renderer_filesystems()


def configure_view(preferences):
    # These are the WebKitGTK properties supported by the production API.
    # A missing property or an ineffective assignment cannot qualify a visit.
    try:
        for name, value in (('zoom-text-only', True), ('javascript-can-open-windows-automatically', False)):
            preferences.set_property(name, value)
            require(preferences.get_property(name) is value, 'settings')
    except (TypeError, ValueError, AttributeError, RuntimeError):
        raise Refused('settings') from None


def gtk_modules():
    import gi
    gi.require_version('Gtk', '3.0')
    gi.require_version('Gdk', '3.0')
    gi.require_version('GdkX11', '3.0')
    gi.require_version('WebKit2', '4.1')
    gi.require_foreign('cairo')
    from gi.repository import Gdk, GdkX11, Gio, GLib, Gtk, WebKit2
    return Gdk, GdkX11, Gio, GLib, Gtk, WebKit2


class RendererLoad:
    def __init__(self):
        self.phase = None
        self.requested = False

    def enter(self):
        require(self.phase is None, 'load')
        self.phase = 'load-entered'
        return self.phase

    def returned(self):
        require(self.phase in ('load-entered', 'load-first-asset'), 'load')
        self.phase = 'load-asset-then-return' if self.phase == 'load-first-asset' else 'load-returned'
        return self.phase

    def request(self, uri):
        if not self.requested:
            require(self.phase in ('load-entered', 'load-returned') and uri == START, 'assets')
            self.requested = True
            return True
        require(uri != START, 'assets')
        return False

    def accepted(self):
        require(self.requested and self.phase in ('load-entered', 'load-returned'), 'assets')
        self.phase = 'load-returned-then-asset' if self.phase == 'load-returned' else 'load-first-asset'
        return self.phase

def inventory_at(root):
    require(set(os.listdir(root)) == {'index.html', 'assets'}, 'assets')
    fd = open_leaf(root, 'assets', os.O_RDONLY | os.O_DIRECTORY)
    try:
        paths = ('index.html', *('assets/' + name for name in sorted(os.listdir(fd))))
        require(len(paths) == 6 and all(asset_path(ORIGIN + '/' + name) == name for name in paths), 'assets')
    finally:
        os.close(fd)
    return {path: sha256(asset_bytes(root, path)).hexdigest() for path in paths}


def verify_inventory(root, expected):
    actual = inventory_at(root)
    require(actual == expected, 'assets')
    return actual


def coordinate(value):
    return journey.integer(value, -6400000, 6400000)


def valid_box(box, *, empty=False):
    return (type(box) is list and len(box) == 4 and all(coordinate(edge) for edge in box)
            and (box[0] <= box[2] and box[1] <= box[3] if empty else box[0] < box[2] and box[1] < box[3]))


def valid_hits(hits):
    return type(hits) is list and len(hits) == 9 and all(type(hit) is bool for hit in hits)


MEASURE_FIELDS = ('box', 'lines', 'clip', 'scroll', 'outline', 'focusVisible', 'unobscured',
                  'rectangleHits', 'paintedHits')


def valid_measure(value, max_lines=24, *, empty=False):
    return (type(value) is dict and value.keys() == set(MEASURE_FIELDS)
            and valid_box(value['box']) and valid_box(value['clip'], empty=True) and type(value['lines']) is list
            and (not value['lines'] if empty else 1 <= len(value['lines']) <= max_lines)
            and all(valid_box(line) for line in value['lines'])
            and type(value['scroll']) is list and len(value['scroll']) <= 12
            and all(type(row) is list and len(row) == 6
                    and all(journey.integer(x, 0, 100000) for x in row[:4])
                    and all(coordinate(x) for x in row[4:]) for row in value['scroll'])
            and type(value['outline']) is list and len(value['outline']) == 2
            and journey.integer(value['outline'][0], 0, 6400)
            and journey.integer(value['outline'][1], -6400, 6400)
            and type(value['focusVisible']) is bool
            and valid_hits(value['rectangleHits']) and valid_hits(value['paintedHits'])
            and value['unobscured'] is all(value['paintedHits']))


BUTTONS = {'navToday', 'navSettings', 'create', 'inbox', 'listings', 'applications', 'profile', 'draft',
           'directions', 'sent', 'unconfirmed', 'todayBack', 'open', 'close', 'retry', 'save', 'remind', 'back'}
APPLICATION_ROW = ('applicationRow', 'applicationHelp', 'applicationRing')
EMPTY = {'note', 'date', 'next', 'blank', 'applicationRing'}
CONTEXT = ('heading', 'review', 'sentStatus', 'unconfirmedStatus', 'delivery', 'goal', 'source',
           'observed', 'version', 'destination', 'receipt', 'received', 'feedback', 'approved', 'message',
           'first', 'blank', 'long', 'cvDigest', 'letterStart', 'letterEnd', 'letterDigest')
MEASUREMENTS = (*sorted(BUTTONS), 'kind', 'date', 'next', 'note', 'cv', 'letter', *CONTEXT, *APPLICATION_ROW)
FOCUS = set().union(*(roles.values() for roles in journey.FOCUS.values()))


def valid_item(label, value):
    # The native controls have no descendant text for their current values.
    # A select can expose its options. The blank paragraph has a real block.
    if label == 'kind' and isinstance(value, dict) and value.get('lines'):
        return valid_measure(value)
    return valid_measure(value, 80 if label in CONTEXT else 24,
                         empty=label in EMPTY or label == 'kind')


def required_context(scope, name):
    phase = journey.PHASE[scope][name]
    fields = journey.names(scope, phase)
    if phase == 'today':
        return fields.union(APPLICATION_ROW)
    if phase == 'list':
        return fields | {'sentStatus', 'unconfirmedStatus'}
    fields.update(('delivery', 'goal', 'source', 'observed', 'version', 'destination'))
    if phase == 'sent':
        fields.update(('receipt', 'received'))
    if phase in journey.READER:
        fields.add('feedback')
    if phase in ('approved', 'cv', 'both'):
        fields.update(('approved', 'message'))
    if phase in ('cv', 'both'):
        fields.update(('first', 'blank', 'long', 'cvDigest'))
    if phase == 'both':
        fields.update(('letterStart', 'letterEnd', 'letterDigest'))
    return fields


def valid_appearance(value, appearance):
    if appearance not in SIZES or type(value) is not dict or value.keys() != {
            'viewport', 'scroll', 'font', 'dark', 'timeZone', *MEASUREMENTS}:
        return False
    width, height = SIZES[appearance]
    return (type(value['viewport']) is list and len(value['viewport']) == 7
            and all(type(x) is int for x in value['viewport'])
            and value['viewport'][:2] == [width * 64, height * 64]
            and 0 < value['viewport'][2] <= width * 64 and 0 < value['viewport'][3] <= height * 64
            and value['viewport'][4:] == [64, 0, 0]
            and value['font'] == f'{journey.FONTS[appearance]}px'
            and value['dark'] is (appearance == 'doubled-dark') and value['timeZone'] is True)


def matching_hits(label, item):
    if item is None:
        return True
    compared = (1, 3, 4, 5, 7) if label in BUTTONS or label in ('note', 'applicationRing') else range(9)
    return all(item['rectangleHits'][index] == item['paintedHits'][index] for index in compared)


def valid_geometry(value, appearance, *, frame=None):
    return (valid_appearance(value, appearance)
            and (frame is None or frame in journey.FRAMES)
            and (frame is None or all((value[key] is not None) == (frame == 'applications') for key in APPLICATION_ROW))
            and type(value['scroll']) is list and len(value['scroll']) == 6
            and all(journey.integer(x, 0, 100000) for x in value['scroll'][:4])
            and all(coordinate(x) for x in value['scroll'][4:])
            and all(value[label] is None or valid_item(label, value[label])
                    for label in MEASUREMENTS)
            and all(matching_hits(label, value[label]) for label in MEASUREMENTS))


def inside(box, clip):
    return clip[0] <= box[0] and clip[1] <= box[1] and box[2] <= clip[2] and box[3] <= clip[3]


def applications_outline(value):
    button = value['applications']
    row, help_text, ring = (value[key] for key in APPLICATION_ROW)
    if not all((row, help_text, ring)):
        return False
    left, top, right, bottom = row['box']
    # In 1/64 CSS pixels the row's single bottom border is outside the
    # containing block. The 3px outline starts another 3px beyond it.
    padding = [left, top, right, bottom - 64]
    outside = [left - 384, top - 384, right + 384, padding[3] + 384]
    clip = row['clip']
    return (button['focusVisible'] and button['outline'][0] == 0
            and ring['focusVisible'] and ring['outline'] == [192, 192]
            and not row['focusVisible'] and not help_text['focusVisible']
            and ring['box'] == padding and button['box'][:3] == padding[:3]
            and help_text['box'][:3] == [left, button['box'][3], right]
            and help_text['box'][3] < padding[3]
            and row['lines'] == button['lines'] + help_text['lines']
            and all(inside(line, item['box']) for item in (button, help_text) for line in item['lines'])
            and all(item['unobscured'] and item['clip'] == clip and item['scroll'] == row['scroll']
                    for item in (button, row, help_text, ring))
            and inside(clip, [0, 0, *value['viewport'][2:4]]) and inside(outside, clip))


def layout(value, focus):
    require(focus in FOCUS and valid_item(focus, value.get(focus)), 'geometry')
    def whole(item):
        return inside(item['box'], item['clip']) and all(inside(line, item['clip']) for line in item['lines'])
    target = value[focus]
    x, y, right, bottom = target['box']
    width, offset = target['outline']
    edge = max(0, width + offset)
    ring = [x - edge, y - edge, right + edge, bottom + edge]
    nearby = {'sent': ('sentStatus',), 'unconfirmed': ('unconfirmedStatus',),
              'review': ('close', 'feedback'), 'close': ('review', 'feedback'), 'retry': ('feedback',),
              'cv': ('first',), 'letter': ('letterStart',)}

    def separated(item):
        x1, y1, x2, y2 = item['box']
        return ring[2] <= x1 or x2 <= ring[0] or ring[3] <= y1 or y2 <= ring[1]
    result = {'actionLinesInside': all(inside(line, target['clip']) for line in target['lines']),
              'actionBoxInside': inside(target['box'], target['clip']),
              'actionHitsInside': all(target['paintedHits']),
              'actionWhole': whole(target) and target['unobscured'],
              'focusOutline': target['focusVisible'] and width > 0 and inside(ring, target['clip']),
              'clearSeparation': all(separated(value[name]) for name in nearby.get(focus, ()) if value[name] is not None),
              'noHorizontalOverflow': value['scroll'][1] <= value['scroll'][0] and all(
                  row[1] <= row[0] for label in MEASUREMENTS if value[label] is not None
                  for row in value[label]['scroll'])}
    if focus == 'applications':
        result['focusOutline'] = applications_outline(value)
    for name in CONTEXT:
        if value[name] is not None:
            result[name + 'Whole'] = whole(value[name])
    return result


def geometry_failure(name, data, flags, scope):
    # Use the same ordered gates for capture and retained evidence. Reading
    # positions have their own target and never substitute for a control.
    if {key for key in MEASUREMENTS if data[key] is not None} != required_context(scope, name):
        return 'geometry-context'
    if not flags['noHorizontalOverflow']:
        return 'geometry-overflow'
    reading = journey.READING.get(name)
    if reading:
        if not flags[reading + 'Whole']:
            return 'geometry-reading-clip'
        return None if data[reading]['unobscured'] else 'geometry-reading-hit'
    if name in FEEDBACK_FRAMES:
        if not flags['feedbackWhole']:
            return 'geometry-feedback-clip'
        if not data['feedback']['unobscured']:
            return 'geometry-feedback-hit'
    if not flags['actionWhole']:
        if not flags['actionBoxInside']:
            return 'geometry-control-box'
        if not flags['actionLinesInside']:
            return 'geometry-control-text'
        return 'geometry-control-hit'
    if not flags['focusOutline']:
        target = data[journey.FOCUS[scope][name]]
        if not target['focusVisible']:
            return 'geometry-focus-visible'
        if name == 'applications':
            return 'geometry-application-row'
        return 'geometry-outline-missing' if target['outline'][0] == 0 else 'geometry-outline-clip'
    return None if flags['clearSeparation'] else 'geometry-separation'


def evidence(name, data, flags, scope):
    return geometry_failure(name, data, flags, scope) is None


class Window:
    def __init__(self, modules, output, appearance, scope, expected, peer, deadline):
        self.gdk, self.x11, self.gio, self.glib, self.gtk, self.webkit = modules
        self.output, self.appearance, self.expected = output, appearance, expected
        self.width, self.height = SIZES[appearance]
        self.scope = scope
        self.frame_names = journey.SCOPES[scope]
        self.dark = appearance == 'doubled-dark'
        self.font = journey.FONTS[appearance]
        self.keys = []
        self.frames = []
        self.failure = None
        self.loaded = False
        self.navigation_admitted = False
        self.served = {}
        self.renderer_load = RendererLoad()
        self.step = 'startup'
        self.deadline = deadline
        self.root = None
        self.surface = None
        self.xid = None
        self.native = None
        require(isinstance(self.gdk.Display.get_default(), self.x11.X11Display), 'environment')
        self.root = os.open(APP, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        try:
            self.inventory()
            self.setup(peer)
        except Exception:
            self.close()
            raise

    def inventory(self):
        require(os.path.samestat(APP.stat(follow_symlinks=False), os.fstat(self.root)), 'assets')
        return verify_inventory(self.root, self.expected)

    def setup(self, peer):
        wk = self.webkit
        self.context = wk.WebContext.new_ephemeral()
        self.context.set_sandbox_enabled(True)
        require(self.context.get_sandbox_enabled() is True, 'sandbox')
        self.context.register_uri_scheme('kareero-review', self.serve)
        security = self.context.get_security_manager()
        security.register_uri_scheme_as_secure('kareero-review')
        security.register_uri_scheme_as_cors_enabled('kareero-review')
        self.view = wk.WebView.new_with_context(self.context)
        manager = self.view.get_user_content_manager()
        manager.add_script(wk.UserScript.new(
            peer, wk.UserContentInjectedFrames.TOP_FRAME, wk.UserScriptInjectionTime.START, None, None))
        prefs = self.view.get_settings()
        configure_view(prefs)
        prefs.set_property('default-font-size', self.font)
        self.view.set_zoom_level(1.0)
        self.gtk.Settings.get_default().set_property('gtk-application-prefer-dark-theme', self.dark)
        self.settings()
        self.view.connect('load-changed', self.load_changed)
        self.view.connect('load-failed', self.load_failed)
        self.view.connect('web-process-terminated', self.web_process_terminated)
        self.view.connect('decide-policy', self.policy)
        self.view.connect('permission-request', self.deny_permission)
        self.view.connect('run-file-chooser', self.deny_chooser)
        self.context.connect('download-started', self.deny_download)
        self.surface = self.gtk.Window()
        self.surface.set_decorated(False)
        self.surface.set_resizable(False)
        self.surface.set_default_size(self.width, self.height)
        self.surface.move(0, 0)
        self.surface.add(self.view)
        self.surface.connect('delete-event', lambda *_: self.fail('ownership') or True)
        self.surface.show_all()
        self.surface.set_focus(self.view)
        self.surface.present()
        require(self.failure is None, self.failure or 'load')
        self.phase(self.renderer_load.enter())
        self.view.load_uri(START)
        self.phase(self.renderer_load.returned())
        self.until(lambda: self.loaded, 'load', 12)
        require(self.renderer_load.phase in ('load-returned-then-asset', 'load-asset-then-return'), 'assets')
        self.until(self.gtk_owner, 'ownership', 5)
        self.native = self.surface.get_window()
        self.xid = self.native.get_xid()
        self.owner()
        geometry = self.xdo('getwindowgeometry', '--shell', str(self.xid), reason='ownership')
        require(re.search(fr'(?m)^WIDTH={self.width}$'.encode(), geometry)
                and re.search(fr'(?m)^HEIGHT={self.height}$'.encode(), geometry), 'ownership')

    def settings(self):
        preferences = self.view.get_settings()
        require(self.context.get_sandbox_enabled() is True
                and self.view.get_zoom_level() == 1.0
                and preferences.get_property('zoom-text-only') is True
                and preferences.get_property('default-font-size') == self.font
                and self.gtk.Settings.get_default().get_property('gtk-application-prefer-dark-theme') is self.dark,
                'settings')

    def serve(self, request):
        try:
            require(self.failure is None, self.failure or 'assets')
            uri = request.get_uri()
            path = asset_path(uri)
            first = self.renderer_load.request(uri)
            data = asset_bytes(self.root, path)
            digest = sha256(data).hexdigest()
            require(self.expected.get(path) == digest, 'assets')
            self.served[path] = digest
            request.finish(self.gio.MemoryInputStream.new_from_bytes(self.glib.Bytes.new(data)), len(data),
                           ASSET_TYPES[Path(path).suffix])
            if first and self.failure is None:
                self.phase(self.renderer_load.accepted())
        except (OSError, ValueError, TypeError, Refused, self.glib.Error):
            self.fail('assets')
            error = self.glib.Error.new_literal(self.gio.io_error_quark(), 'asset refused',
                                                self.gio.IOErrorEnum.NOT_FOUND)
            request.finish_error(error)

    def fail(self, reason):
        if self.failure is None:
            self.failure = reason

    def web_process_terminated(self, *_):
        if self.failure is None:
            self.fail('web-process-terminated')
            try:
                self.output.status(self.step, self.failure)
            except (OSError, Refused):
                pass

    def policy(self, _view, decision, kind):
        if kind == self.webkit.PolicyDecisionType.NAVIGATION_ACTION:
            action = decision.get_navigation_action()
            if action.get_request().get_uri() == START and not self.loaded and not self.navigation_admitted:
                self.navigation_admitted = True
                decision.use()
                return True
            decision.ignore()
            self.fail('load')
            return True
        if kind == self.webkit.PolicyDecisionType.NEW_WINDOW_ACTION:
            decision.ignore()
            self.fail('load')
            return True
        return False

    def deny_permission(self, _view, request):
        request.deny()
        self.fail('load')
        return True

    def deny_chooser(self, _view, request):
        request.cancel()
        self.fail('load')
        return True

    def deny_download(self, _context, download):
        download.cancel()
        self.fail('load')

    def load_changed(self, _view, load_event):
        if load_event == self.webkit.LoadEvent.FINISHED:
            if self.view.get_uri() == START:
                self.loaded = True
            else:
                self.fail('load')

    def load_failed(self, *_):
        self.fail('load')
        return True

    def phase(self, label):
        require(label in PHASES, 'unexpected')
        self.step = label
        self.output.status(label, 'pending')

    def require(self, value, label):
        require(value, label if label in REASONS else 'unexpected')

    def pump(self):
        context = self.glib.MainContext.default()
        for _ in range(64):
            if not context.pending():
                break
            context.iteration(False)
        require(self.failure is None, self.failure or 'unexpected')

    def until(self, condition, reason, seconds):
        end = min(self.deadline, time.monotonic() + seconds)
        while time.monotonic() < end:
            self.pump()
            value = condition()
            if value and time.monotonic() < end:
                return value
            time.sleep(.015)
        raise Refused(reason)

    def xdo(self, *args, reason):
        end = self.deadline - time.monotonic()
        require(end > 0, reason)
        try:
            value = subprocess.run(('/usr/bin/xdotool', *args), stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                   check=True, timeout=min(2, end)).stdout
        except (OSError, subprocess.SubprocessError):
            raise Refused(reason) from None
        require(len(value) <= 400, reason)
        return value

    def gtk_owner(self):
        native = self.surface.get_window()
        return (native is not None and self.surface.get_mapped() and self.view.get_mapped()
                and self.surface.is_active() and self.surface.get_focus() == self.view
                and self.view.has_focus() and native.is_visible()
                and self.view.get_allocated_width() == self.width
                and self.view.get_allocated_height() == self.height
                and self.view.get_uri() == START and not self.view.is_loading())

    def owner(self):
        self.pump()
        require(self.gtk_owner(), 'ownership')
        native = self.surface.get_window()
        # Resolve GTK's internal focus child to its owning application window.
        # The native GTK widget, X window and isolated process must all agree.
        xid = native.get_xid()
        require(native == self.native and xid == self.xid, 'ownership')
        result = self.xdo('getwindowfocus', reason='ownership')
        require(result == f'{xid}\n'.encode('ascii'), 'ownership')
        pid = self.xdo('getwindowpid', str(xid), reason='ownership')
        require(pid == f'{os.getpid()}\n'.encode('ascii'), 'ownership')

    def async_result(self, start, finish, reason):
        result = []
        cancel = self.gio.Cancellable()

        def done(obj, operation, _data):
            try:
                result.append((True, finish(obj, operation)))
            except (TypeError, ValueError, self.glib.Error):
                result.append((False, None))

        start(cancel, done)
        try:
            self.until(lambda: result, reason, 4)
        except Refused:
            cancel.cancel()
            raise
        require(result[0][0], reason)
        return result[0][1]

    def read(self, expression, world=None, *, geometry=False):
        self.owner()
        script = 'JSON.stringify((' + expression + ') ?? null)'
        value = self.async_result(
            lambda cancel, done: self.view.evaluate_javascript(script, -1, world, None, cancel, done, None),
            lambda obj, operation: obj.evaluate_javascript_finish(operation).to_string(), 'javascript')
        require(type(value) is str and len(value) <= (16384 if geometry else 8192), 'javascript')
        try:
            return json.loads(value)
        except ValueError:
            raise Refused('javascript') from None

    def close(self):
        if self.surface is not None:
            self.surface.destroy()
            self.surface = None
        if self.root is not None:
            os.close(self.root)
            self.root = None


    def key(self, key, checkpoint, reverse_edge):
        require(key in journey.KEYS, 'input')
        require(journey.within_budget([*self.keys, key], self.scope, self.appearance), 'gesture-limit')
        if key == 'shift+Tab':
            require(self.step in journey.SCOPES[self.scope] and self.step in journey.RETURN_PHASES, 'input')
        if key in ('Up', 'Down'):
            require(self.step in journey.SCOPES[self.scope] and self.step in journey.READING, 'input')
        if key in ('a', 's', 'k'):
            letters = ''.join(old for old in self.keys if old in ('a', 's', 'k'))
            require(self.scope == 'changed' and (
                self.step == 'draft' and letters + key in ('a','as','ask')
                or self.step == 'continued' and letters == 'ask' and key == 'a'), 'input')
        # Explicit edges keep Shift pressed across the physical reverse Tab.
        sequence = (('keydown', 'Shift_L'), ('keydown', 'Tab'),
                    ('keyup', 'Tab'), ('keyup', 'Shift_L'))
        self.owner()
        checkpoint()
        self.owner()
        if key == 'shift+Tab':
            require(callable(reverse_edge), 'input')
            for position, (operation, symbol) in enumerate(sequence, 1):
                self.owner()
                require(time.monotonic() < self.deadline, f'reverse-time-{position}')
                self.xdo(operation, symbol, reason='input')
                self.pump_after_input(.02, f'reverse-time-{position}')
                self.owner()
                reverse_edge(position)
        else:
            self.xdo('key', '--clearmodifiers', '--delay', '35', key, reason='input')
        self.keys.append(key)
        self.pump_after_input(.35 if key in ('Up', 'Down') else .09)
        self.owner()

    def pump_after_input(self, seconds, reason='input'):
        end = time.monotonic() + seconds
        require(end < self.deadline, reason)
        while time.monotonic() < end:
            self.pump()
            remaining = end - time.monotonic()
            if remaining > 0:
                time.sleep(min(.005, remaining))
        require(time.monotonic() < self.deadline, reason)

    def appearance_ready(self):
        self.settings()
        return valid_appearance(self.paint_geometry()[1], self.appearance)

    def paint_geometry(self):
        # Send repeated property names once through the same bounded JS channel.
        # Retain every measurement, every null and the full outer key check.
        sample = self.read("""(() => {
          const serial = window.applicationVisit.paint(), data = window.applicationVisit.measure();
          const fields = """ + json.dumps(MEASURE_FIELDS) + """;
          for (const [key, row] of Object.entries(data)) {
            if (['viewport', 'scroll', 'font', 'dark', 'timeZone'].includes(key) || row === null) continue;
            if (typeof row !== 'object' || Array.isArray(row) || Reflect.ownKeys(row).length !== fields.length ||
                !fields.every(field => Object.hasOwn(row, field))) return null;
            data[key] = fields.map(field => row[field]);
          }
          return [serial, data];
        })()""", geometry=True)
        require(type(sample) is list and len(sample) == 2 and valid_appearance(sample[1], self.appearance),
                'geometry-measurement')
        data = sample[1]
        for key in MEASUREMENTS:
            row = data[key]
            if row is not None:
                require(type(row) is list and len(row) == len(MEASURE_FIELDS), 'geometry-measurement')
                data[key] = dict(zip(MEASURE_FIELDS, row, strict=True))
        require(valid_geometry(data, self.appearance), 'geometry-measurement')
        return sample

    def frame(self, name, focus, observe):
        from frames import clean, MAX_FILE
        require(len(self.frames) < len(self.frame_names) and name == self.frame_names[len(self.frames)], 'export')
        self.owner()
        self.settings()
        previous = None

        def measure(*, after_capture=False):
            observed = observe(after_capture=after_capture)
            require(type(observed) is list and len(observed) == 2 and journey.integer(observed[0], 1, 20000)
                    and valid_geometry(observed[1], self.appearance, frame=name), 'geometry-measurement')
            require(focus in FOCUS and valid_item(focus, observed[1][focus]), 'geometry-focus-evidence')
            return observed

        def stable():
            nonlocal previous
            current = measure()
            if previous is not None:
                require(current[0] >= previous[0], 'geometry')
                if current[0] > previous[0] and current[1] == previous[1]:
                    return current
            previous = current
            return None

        serial, before = self.until(stable, 'snapshot-viewport-changed', 2)
        wk = self.webkit
        surface = self.async_result(
            lambda cancel, done: self.view.get_snapshot(wk.SnapshotRegion.VISIBLE, wk.SnapshotOptions.NONE,
                                                        cancel, done, None),
            lambda obj, operation: obj.get_snapshot_finish(operation), 'snapshot-image')
        require(surface is not None and surface.get_width() == self.width and surface.get_height() == self.height,
                'snapshot-image')
        final_serial, after = measure(after_capture=True)
        require(final_serial >= serial and after == before, 'snapshot-viewport-changed')
        self.settings()
        out = io.BytesIO()
        try:
            surface.write_to_png(out)
            require(out.tell() <= MAX_FILE, 'snapshot-image')
            data = clean(out.getvalue(), self.width, self.height)
        except Exception:
            raise Refused('snapshot-image') from None
        self.owner()
        self.output.put(name + '.png', data)
        flags = layout(before, focus)
        failure = geometry_failure(name, before, flags, self.scope)
        if failure is not None:
            raise Refused(failure)
        self.frames.append({'name': name, 'focus': focus, 'measurements': before, 'layout': flags,
                            'sha256': sha256(data).hexdigest()})


def main(args):
    stage, reason, output, window = 'startup', 'unexpected', None, None
    complete = False
    try:
        require(len(args) == 3, 'environment')
        product, appearance, scope = args
        require(all(pins for _, _, pins in SUBJECTS.values()), 'environment')
        require(product in SUBJECTS and appearance in journey.FONTS and scope in journey.SCOPES and scope == product and os.getuid() != 0
                and os.environ.get('GDK_BACKEND') in (None, 'x11')
                and 'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS' not in os.environ, 'environment')
        output = Output(scope)
        output.status(stage, 'pending')
        stage = 'load-renderer'
        with Path(__file__).with_name('peer.js').open('rb') as script:
            text = script.read(128 * 1024 + 1)
        require(0 < len(text) <= 128 * 1024, 'assets')
        try:
            modules = gtk_modules()
        except (ImportError, ValueError, RuntimeError):
            raise Refused('gtk') from None
        peer = ('window.compareOriginalApplications = ' + ('true' if product == 'changed' else 'false') + ';\n' +
                text.decode('utf-8'))
        window = Window(modules, output, appearance, scope, SUBJECTS[product][2], peer,
                        time.monotonic() + 75)
        ledger = journey.visit(window, scope)
        require(len(window.frames) == len(journey.SCOPES[scope])
                and window.keys == [row[0] for row in ledger['keys']], 'export')
        gtk, wk = window.gtk, window.webkit

        def version(library):
            return '.'.join(str(part()) for part in
                            (library.get_major_version, library.get_minor_version, library.get_micro_version))

        inventory = window.inventory()
        require('index.html' in window.served and any(name.endswith('.js') for name in window.served)
                and any(name.endswith('.css') for name in window.served)
                and all(inventory.get(name) == digest for name, digest in window.served.items()), 'assets')
        value = {'schema': 'original-application-window-v1', 'product': product, 'appearance': appearance, 'scope': scope,
                 'outcome': 'observed', 'viewport': {'width': window.width, 'height': window.height}, 'dark': window.dark,
                 'defaultFont': window.font, 'versions': {'gtk': version(gtk), 'webkit': version(wk)},
                 'inventory': inventory, 'served': window.served, 'frames': window.frames,
                 'keyCount': len(window.keys), 'ledger': ledger}
        window.close()
        output.put('result.json', json_line(value))
        output.status('finished', 'success')
        complete = True
        return 0
    except Refused as failure:
        if failure.args and failure.args[0] in REASONS:
            reason = failure.args[0]
    except (OSError, ValueError, TypeError, RuntimeError, KeyError, AttributeError):
        pass
    finally:
        if window is not None:
            try:
                if not complete and window.root is not None:
                    window.inventory()
            except (OSError, Refused):
                if reason == 'unexpected':
                    reason = 'assets'
            finally:
                window.close()
        if output is not None:
            try:
                if not complete:
                    if output.last_reason == 'web-process-terminated':
                        stage, reason = output.last_phase, output.last_reason
                    elif output.last_phase not in (None, 'startup'):
                        stage = output.last_phase
                    output.status(stage, reason)
            except (OSError, Refused):
                pass
            finally:
                output.close()
    return 1


if __name__ == '__main__':
    os.umask(0o027)
    if sys.argv[1:] == ['--sandbox-probe']:
        try:
            sandbox_probe()
        except (OSError, ValueError, Refused, subprocess.SubprocessError):
            sys.exit(1)
        sys.exit(0)
    sys.exit(main(sys.argv[1:]))
