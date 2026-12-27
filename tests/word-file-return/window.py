"""Private GTK3 and WebKitGTK toolbar-independent renderer observer."""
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

import visit as journey


APP = Path('/visit/app')
RESULT = Path('/visit/result')
ORIGIN = 'kareero-review://application'
START = ORIGIN + '/index.html'
VIEWPORTS = {'regular': (960, 700), 'compact': (600, 480)}
FRAME_FOCUS = {
    'editor': 'draft-heading', 'reviewed': 'save-file', 'save-decision': 'save-file',
    'unconfirmed-decision': 'file-check', 'restored': 'draft-heading',
    'check-decision': 'file-check', 'confirmed': 'file-saved',
}
FOCUS = ('draft-heading', 'review-file', 'save-file', 'file-check', 'file-saved')
FRAME_FILES = tuple(f'{name}.png' for name in FRAME_FOCUS)
POINTER_CONTROLS = {
    'review': ('direct', 'present-file', 'Review CV file'),
    'save': ('direct', 'save-file', 'Save this document'),
    'check': ('agent', 'file-check', 'Check this file save'),
}
LOAD_PHASES = ('load-entered', 'load-returned', 'load-first-asset',
               'load-returned-then-asset', 'load-asset-then-return')
PHASES = ('startup', 'load-renderer', *LOAD_PHASES, *journey.PHASES, 'capture', 'finished')
POINTER_REASONS = (
    'pointer-arm', 'pointer-target-changed', 'pointer-sequence', 'pointer-focus',
    'pointer-incomplete', 'pointer-extra-activation', 'pointer-document-focus', 'pointer-opener-focus',
    'pointer-other-focus', 'pointer-owner-lost', 'pointer-body-transition', 'pointer-selection',
)
REASONS = (
    'pending', 'success', 'environment', 'assets', 'gtk', 'sandbox', 'settings', 'load', 'ownership',
    'web-process-terminated', 'javascript', 'wait-expired', 'input', 'snapshot', 'export', 'unexpected',
    *journey.REASONS, 'settle-target-missing', 'settle-target-disabled', 'settle-target-changed', 'settle-focus-lost',
    'settle-session-changed', 'settle-tab-exhausted', 'settle-hidden-edge', 'settle-obscured-center',
    'settle-viewport-changed', 'settle-frame-state', 'snapshot-image',
    'settle-top-edge', 'settle-bottom-edge', 'settle-horizontal-edge', 'settle-vertical-edges',
    'settle-page-overflow', 'settle-arrow-stopped', 'settle-scroll-reversed', 'settle-scroll-overshoot',
    'snapshot-viewport-changed', *POINTER_REASONS, 'settle-scroll-distance', 'selection-changed',
)
REASON_PHASES = {
    'snapshot-viewport-changed': tuple(FRAME_FOCUS),
    **{reason: tuple(POINTER_CONTROLS) for reason in POINTER_REASONS},
    **{reason: ('check',) for reason in journey.REASONS if reason.startswith('check-approach-')},
}
INPUTS = ('Tab', 'shift+Tab', 'Return', 'Home', 'Up', 'Down')
PENDING_LAYOUT = (
    'settle-hidden-edge', 'settle-obscured-center', 'settle-viewport-changed',
    'settle-top-edge', 'settle-bottom-edge', 'settle-horizontal-edge', 'settle-vertical-edges',
)
NODE_IDENTITIES = """
(() => {
  const identities = new Map();
  let next = 0, displayFrame = 0, scheduled = false;
  Object.defineProperty(window, 'choiceFrame', { value() {
    if (!scheduled) {
      scheduled = true;
      requestAnimationFrame(() => { ++displayFrame; scheduled = false; });
    }
    return displayFrame;
  }});
  Object.defineProperty(window, 'choiceNodes', { value(node) {
    if (!(node instanceof Node) || !node.isConnected) return null;
    if (!identities.has(node)) {
      if (next >= 4096) return null;
      identities.set(node, ++next);
    }
    return identities.get(node);
  }});
})();
"""

ASSET_TYPES = {
    '.html': 'text/html', '.js': 'application/javascript', '.css': 'text/css',
    '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp',
    '.woff': 'font/woff', '.woff2': 'font/woff2', '.ico': 'image/x-icon',
}
MAX_ASSET = 16 * 1024 * 1024
MAX_INPUT = 320


# A private script world shares the DOM, not application globals. Observe one
# real gesture in capture order, without preventing an event or changing focus.
POINTER_WORLD = 'word-file-activation-observer'
ARM_POINTER = """
(() => {
  const name = '__finishWordObservation';
  const [key, title] = POINTER_TARGET;
  const editor = '#main-content .campaign-cv-draft';
  const selector = editor + ' .campaign-cv-file button[data-cv-focus="' + key + '"]';
  const targets = () => [...document.querySelectorAll(selector)]
    .filter(button => button.isConnected && button.textContent.trim() === title &&
      !button.closest('[hidden], [inert], [aria-hidden="true"]'));
  const ready = target => !target.disabled && target.getAttribute('aria-disabled') !== 'true';
  const explained = target => {
    if (key === 'present-file') return true;
    const save = key === 'save-file';
    const id = save ? 'campaign-cv-reviewed-revision' : 'campaign-cv-file-recovery-status';
    const text = save ? 'Reviewed revision 2. File not yet saved.' : 'Revision 2. Check the original file save.';
    const matches = document.querySelectorAll('[id="' + id + '"]');
    if (matches.length !== 1) return false;
    const note = matches[0], box = note.getBoundingClientRect();
    return note.parentElement === target.parentElement && note.textContent.trim() === text &&
      !note.closest('[hidden], [inert], [aria-hidden="true"]') &&
      getComputedStyle(note).visibility === 'visible' &&
      box.width > 0 && box.height > 0 && box.left >= 0 && box.top >= 0 &&
      box.right <= innerWidth && box.bottom <= innerHeight &&
      (save ? target.id === 'campaign-cv-save-document' &&
        document.querySelectorAll('[id="campaign-cv-save-document"]').length === 1 &&
        target.getAttribute('aria-labelledby') === target.id + ' ' + id
        : target.getAttribute('aria-describedby') === id);
  };
  const matches = targets();
  const owner = document.activeElement;
  const selection = () => {
    const s = document.getSelection();
    return s && s.isCollapsed ? [s.anchorNode, s.anchorOffset, s.focusNode, s.focusOffset] : null;
  };
  if (name in window || matches.length !== 1 || !document.hasFocus()
      || !owner?.closest(editor)) return false;
  const target = matches[0], savedSelection = selection();
  if (!ready(target) || !explained(target) || target.contains(owner) || !savedSelection
      || target.ownerDocument !== document || owner.ownerDocument !== document) return false;
  const bounds = target.getBoundingClientRect();
  const x = Math.floor((bounds.left + bounds.right) / 2);
  const y = Math.floor((bounds.top + bounds.bottom) / 2);
  const sameHit = () => {
    const current = targets(), box = target.getBoundingClientRect();
    return current.length === 1 && current[0] === target && ready(target) && explained(target)
      && box.left === bounds.left && box.top === bounds.top
      && box.right === bounds.right && box.bottom === bounds.bottom
      && target.contains(document.elementFromPoint(x, y));
  };
  if (!sameHit()) return false;
  const sequence = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click'];
  const events = [...sequence, 'pointercancel', 'dblclick', 'auxclick', 'focus', 'focusin', 'blur'];
  let position = 0, failure = null, blurred = false, transfer = 0, released = false;
  const fail = reason => { failure ??= reason; };
  function observe(event) {
    const kind = event.type;
    const active = document.activeElement;
    if (kind === 'focus' || kind === 'focusin' || kind === 'blur') {
      if (!document.hasFocus()) fail('pointer-document-focus');
      if (position === sequence.length) {
        if (event.target === target) {
          if (transfer === 2 && !released && kind === 'blur' && event.isTrusted) released = true;
          else fail('pointer-opener-focus');
        }
        return;
      }
      if (kind === 'blur' && event.isTrusted && event.target === owner
          && (position === 1 || position === 2) && !blurred
          && (active === owner || active === document.body)) {
        blurred = true;
        return;
      }
      if (event.target === target) {
        const chosen = selection();
        if (!event.isTrusted || !blurred || (position !== 1 && position !== 2) || active !== target) {
          fail('pointer-opener-focus');
        } else if (!owner.isConnected || owner.ownerDocument !== document) {
          fail('pointer-owner-lost');
        } else if (!sameHit() || target.ownerDocument !== document) {
          fail('pointer-target-changed');
        } else if (!chosen || !chosen.every((part, i) => part === savedSelection[i])) {
          fail('pointer-selection');
        } else if (kind === 'focus' && transfer === 0) {
          transfer = 1;
        } else if (kind === 'focusin' && transfer === 1) {
          transfer = 2;
        } else {
          fail('pointer-opener-focus');
        }
        return;
      }
      if (!(blurred && transfer === 0 && event.isTrusted && event.target === document.body
            && (position === 1 || position === 2))) fail(event.target === document.body || (kind === 'blur' && event.target === owner)
              ? 'pointer-body-transition' : 'pointer-other-focus');
      return;
    }
    if (position === sequence.length) { fail('pointer-extra-activation'); return; }
    if (!sameHit() || !target.contains(event.target) || event.clientX !== x || event.clientY !== y)
      fail('pointer-target-changed');
    const chosen = selection();
    if (!document.hasFocus()) fail('pointer-document-focus');
    if (!owner.isConnected || (position === 0 && active !== owner)) fail('pointer-owner-lost');
    if (active === target && transfer !== 2) fail('pointer-opener-focus');
    else if (active !== target && (transfer !== 0 || active !== (position === 0 || !blurred ? owner : document.body)))
      fail(active === document.body ? 'pointer-body-transition' : 'pointer-other-focus');
    if (!chosen || !chosen.every((part, i) => part === savedSelection[i])) fail('pointer-selection');
    if (!event.isTrusted || kind !== sequence[position] || event.button !== 0
        || ((kind === 'pointerdown' || kind === 'pointerup') && (event.pointerType !== 'mouse' || !event.isPrimary))
        || (kind === 'click' && event.detail !== 1)) fail('pointer-sequence');
    if (!failure) position++;
  }
  for (const kind of events) window.addEventListener(kind, observe, {capture: true, passive: true});
  window[name] = function finish() {
    for (const kind of events) window.removeEventListener(kind, observe, true);
    delete window[name];
    if (failure) return failure;
    if (!document.hasFocus()) return 'pointer-document-focus';
    if (transfer === 1 || (target.contains(document.activeElement) && (transfer !== 2 || released)))
      return 'pointer-opener-focus';
    const chosen = selection();
    if (!chosen || !chosen.every((part, i) => part === savedSelection[i])) return 'pointer-selection';
    return position === sequence.length ? (transfer === 2 ? 'opener-transfer' : 'no-focus') : 'pointer-incomplete';
  };
  return true;
})()
"""
CHECK_APPROACH_INPUT = """
(() => {
  const name = '__wordApproachObservation';
  const selector = '#main-content .campaign-cv-draft button[data-cv-focus="wording-check"]';
  const owner = document.activeElement;
  if (name in window || !owner?.matches(selector) || !document.hasFocus()) return false;
  let edges = 0, expected = 0, invalid = false;
  const types = ['keydown', 'keyup', 'pointerdown', 'pointerup', 'pointermove', 'click', 'wheel',
    'touchstart', 'dragstart', 'focusout', 'blur', 'focusin', 'focus', 'visibilitychange'];
  const observe = event => {
    if (!event.isTrusted || !document.hasFocus() || document.activeElement !== owner) {
      invalid = true;
      return;
    }
    if (event.type === 'pointermove' && event.movementX === 0 && event.movementY === 0) return;
    if (event.target !== owner || edges >= expected || event.repeat || event.isComposing ||
        event.altKey || event.ctrlKey || event.metaKey || event.shiftKey ||
        event.getModifierState?.('AltGraph') ||
        event.key !== 'ArrowDown' || event.code !== 'ArrowDown' || event.keyCode !== 40 ||
        event.type !== (edges % 2 === 0 ? 'keydown' : 'keyup')) invalid = true;
    else edges++;
  };
  for (const type of types) window.addEventListener(type, observe, {capture:true, passive:true});
  window[name] = {
    begin() {
      if (invalid || edges !== expected || expected >= 48) return false;
      expected += 2;
      return true;
    },
    count() { return invalid ? -1 : edges; },
    stop() {
      for (const type of types) window.removeEventListener(type, observe, true);
      delete window[name];
      return !invalid && edges === expected;
    }
  };
  return true;
})()
"""
CHECK_REVERSE_INPUT = """
((probe, continuity, expected) => {
  const name = '__wordReverseObservation';
  const check = document.activeElement;
  const wording = document.querySelectorAll(
    '#main-content .campaign-cv-draft button[data-cv-focus="wording-check"]');
  const same = (left, right) => JSON.stringify(left) === JSON.stringify(right);
  if (name in window || !document.hasFocus() || wording.length !== 1 ||
      !same(probe(), expected) || window.choiceNodes(check) !== expected.pin.target ||
      window.choiceNodes(wording[0]) !== expected.pin.owner) return false;
  const previous = wording[0];
  const types = ['keydown', 'keyup', 'pointerdown', 'pointerup', 'pointermove', 'click', 'wheel',
    'touchstart', 'dragstart', 'blur', 'focusout', 'focus', 'focusin', 'visibilitychange'];
  const handoff = ['blur', 'focusout', 'focus', 'focusin'];
  let keys = 0, focus = 0, failure = null;
  const ownerReason = () => keys < 2 ? 'check-approach-check-owner' : 'check-approach-wording-owner';
  const unchanged = () => same(continuity(), expected);
  const observe = event => {
    if (failure) return;
    if (!event.isTrusted) {
      failure = 'check-approach-unrelated-input';
      return;
    }
    if (!document.hasFocus() || !unchanged()) {
      failure = ownerReason();
      return;
    }
    if (event.type === 'pointermove' && event.movementX === 0 && event.movementY === 0 &&
        (document.activeElement === check || document.activeElement === previous)) return;
    if (handoff.includes(event.type)) {
      const leaving = focus < 2;
      if (keys !== 2 || event.type !== handoff[focus] ||
          event.target !== (leaving ? check : previous) ||
          event.relatedTarget !== (leaving ? previous : check) ||
          (!leaving && document.activeElement !== previous)) failure = ownerReason();
      else focus++;
      return;
    }
    if (event.type !== 'keydown' && event.type !== 'keyup') {
      failure = 'check-approach-unrelated-input';
      return;
    }
    if (keys < 4) {
      const owner = keys < 2 ? check : previous;
      if (event.target !== owner || document.activeElement !== owner || (keys >= 2 && focus !== 4)) {
        failure = ownerReason();
        return;
      }
    }
    const shift = keys === 0 || keys === 3;
    if (keys >= 4 || event.type !== (keys < 2 ? 'keydown' : 'keyup') ||
        event.repeat || event.isComposing || event.altKey || event.ctrlKey || event.metaKey ||
        event.getModifierState?.('AltGraph') || typeof event.shiftKey !== 'boolean' ||
        (keys < 3 && !event.shiftKey) ||
        (shift ? event.code !== 'ShiftLeft' || event.keyCode !== 16 || event.key !== 'Shift' :
          event.code !== 'Tab' || event.keyCode !== 9 ||
          !['Tab', 'ISO_Left_Tab', 'Unidentified', ''].includes(event.key))) {
      failure = 'check-approach-key-phase';
      return;
    }
    keys++;
  };
  for (const type of types) window.addEventListener(type, observe, {capture:true, passive:true});
  window[name] = {
    admit() {
      if (failure) return failure;
      if (keys !== 0 || focus !== 0) return 'check-approach-key-phase';
      return same(probe(), expected) ? 'ready' : 'check-approach-check-owner';
    },
    state() {
      if (failure) return failure;
      if (!document.hasFocus() || !unchanged()) return ownerReason();
      if (keys !== 4) return 'pending';
      return focus === 4 && document.activeElement === previous ? 'ready' : ownerReason();
    },
    stop() {
      const state = this.state();
      for (const type of types) window.removeEventListener(type, observe, true);
      delete window[name];
      return state;
    },
  };
  return true;
})
"""
CHECK_REVERSE_FAILURES = (
    'check-approach-check-owner', 'check-approach-wording-owner',
    'check-approach-key-phase', 'check-approach-unrelated-input',
)
STOP_CHECK_REVERSE = 'window.__wordReverseObservation?.stop()'


STOP_CHECK_APPROACH = 'window.__wordApproachObservation?.stop() === true'


FINISH_POINTER = 'window.__finishWordObservation?.() ?? "pointer-incomplete"'


def pointer_script(reply, phase):
    control = POINTER_CONTROLS.get(phase)
    require(control is not None and reply == control[0], 'pointer-arm')
    return ARM_POINTER.replace('POINTER_TARGET', json.dumps(control[1:]), 1)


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
            require(len(value) == original.st_size == final.st_size
                    and original.st_mtime_ns == final.st_mtime_ns, 'assets')
            return value
    finally:
        if parent != root_fd:
            os.close(parent)


def json_line(value):
    return (json.dumps(value, separators=(',', ':'), allow_nan=False) + '\n').encode('ascii')


class Output:
    def __init__(self):
        self.fd = os.open(RESULT, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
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
        require(name in ('result.json', *FRAME_FILES)
                and name not in self.names and type(data) is bytes and 0 < len(data) <= MAX_ASSET, 'export')
        fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                     0o640, dir_fd=self.fd)
        with os.fdopen(fd, 'wb') as file:
            file.write(data)
        self.names.add(name)

    def close(self):
        os.close(self.fd)


# Enums bind the actual DOM focus on each approved frame to a closed value.
FOCUS_FACTS = """
const editor = '#main-content .campaign-cv-draft';
const focusNodes = [
  ['draft-heading', '[data-cv-focus="heading"]', 'Campaign CV draft'],
  ['review-file', 'button[data-cv-focus="present-file"]', 'Review CV file'],
  ['save-file', 'button[data-cv-focus="save-file"]', 'Save this document'],
  ['file-check', 'button[data-cv-focus="file-check"]', 'Check this file save'],
  ['file-saved', '[data-cv-focus="file-saved"][role="group"]', null],
];
const active = document.activeElement;
const item = focusNodes.find(([, selector, title]) => active?.matches(editor + ' ' + selector)
  && (title === null || active.textContent.trim() === title));
if (!item || !document.hasFocus() || !document.querySelector('#app')?.contains(active)
    || active.closest('[hidden],[inert],[aria-hidden="true"]')) return null;
const rect = active.getBoundingClientRect();
const inside = rect.width > 0 && rect.height > 0 && rect.left >= 0 && rect.top >= 0
  && rect.right <= innerWidth && rect.bottom <= innerHeight;
const hit = inside && active.contains(document.elementFromPoint(
  (rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2));
return {width: innerWidth, height: innerHeight, dark: matchMedia('(prefers-color-scheme: dark)').matches,
  focus: item[0], focusWithin: inside, focusUnobscured: hit, scrollX: Math.round(scrollX), scrollY: Math.round(scrollY)};
"""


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


class Window:
    def __init__(self, modules, output, size, peer, reply):
        self.reply = reply
        self.gdk, self.x11, self.gio, self.glib, self.gtk, self.webkit = modules
        self.output = output
        self.width, self.height = VIEWPORTS[size]
        self.dark = size == 'compact'
        self.zoom = 200 if self.dark else 100
        self.keys = self.pointers = 0
        self.pointer_paths = []
        self.frames = []
        self.failure = None
        self.loaded = False
        self.renderer_load = RendererLoad()
        self.step = 'startup'
        self.deadline = time.monotonic() + 85
        self.root = None
        self.surface = None
        require(isinstance(self.gdk.Display.get_default(), self.x11.X11Display), 'environment')

        self.root = os.open(APP, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        try:
            self.setup(peer)
        except Exception:
            try:
                self.close()
            except (OSError, RuntimeError):
                pass
            raise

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
        # The policy admits only START in this context, including after the peer is installed.
        manager = self.view.get_user_content_manager()
        for script in (peer, NODE_IDENTITIES):
            manager.add_script(wk.UserScript.new(
                script, wk.UserContentInjectedFrames.TOP_FRAME, wk.UserScriptInjectionTime.START, None, None))
        configure_view(self.view.get_settings())
        self.view.set_zoom_level(self.zoom / 100)
        self.gtk.Settings.get_default().set_property('gtk-application-prefer-dark-theme', self.dark)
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
        require(self.failure is None, self.failure or 'load')
        self.phase(self.renderer_load.returned())
        self.until(lambda: self.loaded, 'load', 12)
        require(self.renderer_load.phase in ('load-returned-then-asset', 'load-asset-then-return'), 'assets')
        self.until(self.gtk_owner, 'ownership', 5)
        self.owner()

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
            if action.get_request().get_uri() == START and not self.loaded:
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

    def serve(self, request):
        try:
            require(self.failure is None, self.failure or 'assets')
            uri = request.get_uri()
            relative = asset_path(uri)
            first = self.renderer_load.request(uri)
            data = asset_bytes(self.root, relative)
        except (OSError, ValueError, Refused):
            self.fail('assets')
            error = self.glib.Error.new_literal(self.gio.io_error_quark(), 'asset refused',
                                                self.gio.IOErrorEnum.NOT_FOUND)
            request.finish_error(error)
            return
        try:
            request.finish(self.gio.MemoryInputStream.new_from_bytes(self.glib.Bytes.new(data)), len(data),
                           ASSET_TYPES[Path(relative).suffix])
            if first and self.failure is None:
                self.phase(self.renderer_load.accepted())
        except (OSError, ValueError, TypeError, Refused, self.glib.Error):
            self.fail('assets')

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

    def read(self, expression, world=None):
        self.owner()
        script = 'JSON.stringify((' + expression + ') ?? null)'
        value = self.async_result(
            lambda cancel, done: self.view.evaluate_javascript(script, -1, world, None, cancel, done, None),
            lambda obj, operation: obj.evaluate_javascript_finish(operation).to_string(), 'javascript')
        require(type(value) is str and len(value) <= 8192, 'javascript')
        try:
            return json.loads(value)
        except ValueError:
            raise Refused('javascript') from None

    def wait(self, expression, label):
        return self.until(lambda: self.read(expression) is True, label, 7)

    def wait_control(self, expression):
        reason = 'settle-target-missing'

        def observe():
            nonlocal reason
            current = self.read(expression)
            require(type(current) is dict and type(current.get('state')) is str, 'settle-target-changed')
            state = current['state']
            if state in ('settle-target-missing', 'settle-target-disabled'):
                reason = state
                return None
            require(state in ('traverse', 'ready', *PENDING_LAYOUT),
                    state if state in REASONS else 'settle-target-changed')
            identity = current.get('identity')
            require(type(identity) is int and identity > 0, 'settle-target-changed')
            return current

        try:
            return self.until(observe, 'wait-expired', 7)
        except Refused as failure:
            if str(failure) == 'wait-expired':
                raise Refused(reason) from None
            raise

    def key(self, key, *, pinned=None, expected=None):
        require(key in INPUTS and self.keys + self.pointers < MAX_INPUT, 'input')
        self.owner()
        if pinned is not None:
            current = self.read(pinned)
            require(type(current) is dict and type(current.get('state')) is str, 'settle-target-changed')
            state = current['state']
            require(state == 'ready', state if state in REASONS else 'settle-target-changed')
            if expected is not None:
                require(current == expected, 'settle-viewport-changed')
        self.xdo('key', key, reason='input')
        self.keys += 1
        self.owner()

    def settle(self, expression, *, after=None, direction=None):
        return self.settle_observations(lambda: self.read(expression), after=after, direction=direction)

    def settle_observations(self, observe, *, after=None, direction=None, distinct_frames=False,
                            reached_scroll=None):
        deadline = min(self.deadline, time.monotonic() + 7)
        previous = None
        previous_frame = None
        position = reached_scroll
        reason = 'settle-arrow-stopped' if after is not None else 'settle-viewport-changed'
        while time.monotonic() < deadline:
            value = observe()
            require(type(value) is dict and type(value.get('state')) is str, 'settle-target-changed')
            state = value['state']
            frame = None
            if distinct_frames:
                frame = value.get('displayFrame')
                require(type(frame) is int and frame >= 0
                        and (previous_frame is None or frame >= previous_frame),
                        'settle-viewport-changed')
                value = {key: fact for key, fact in value.items() if key != 'displayFrame'}
            if state != 'ready':
                if after is not None and state == 'settle-hidden-edge':
                    raise Refused(state)
                require(state in PENDING_LAYOUT, state if state in REASONS else 'unexpected')
                previous, reason = None, state
            else:
                geometry = value.get('details', value)
                progressed = after is None or arrow_progress(after, geometry, direction)
                if after is not None and progressed:
                    scroll = geometry['viewport'][3]
                    require(position is None or (scroll >= position if direction == 'Down' else scroll <= position),
                            'settle-scroll-reversed')
                    position = scroll
                if not progressed:
                    require(position is None, 'settle-scroll-reversed')
                    previous, reason = None, 'settle-arrow-stopped'
                elif value == previous and (not distinct_frames or frame > previous_frame):
                    require(time.monotonic() < deadline, 'settle-viewport-changed')
                    return value
                elif value != previous:
                    previous, reason = value, 'settle-viewport-changed'
            previous_frame = frame
            self.pump()
            remaining = deadline - time.monotonic()
            if remaining > 0:
                time.sleep(min(.025, remaining))
        raise Refused(reason)

    def reverse_check(self, focused_probe, expected, continuity):
        self.owner()
        require(self.keys + self.pointers < MAX_INPUT, 'input')
        arm = (f'{CHECK_REVERSE_INPUT}(() => ({focused_probe}), () => ({continuity}), '
               f'{json.dumps(expected)})')
        require(self.read(arm) is True, 'check-approach-arm')
        try:
            admission = self.read('window.__wordReverseObservation?.admit()')
            require(admission == 'ready', admission if admission in CHECK_REVERSE_FAILURES
                    else 'check-approach-arm')
            self.xdo('keydown', 'Shift_L', 'keydown', 'Tab', 'keyup', 'Tab', 'keyup', 'Shift_L',
                     reason='check-approach-key-phase')
            self.keys += 1
            self.owner()

            def complete():
                state = self.read('window.__wordReverseObservation?.state()')
                if state == 'pending':
                    return False
                require(state == 'ready', state if state in CHECK_REVERSE_FAILURES else 'check-approach-finish')
                return True

            self.until(complete, 'check-approach-finish', 2)
            self.owner()
            # Close the reverse witness and arm the Down witness in the same renderer evaluation.
            result = self.read(f"""(() => {{
                const state = {STOP_CHECK_REVERSE};
                if (state !== 'ready') return state;
                return ({CHECK_APPROACH_INPUT}) === true ? 'ready' : 'check-approach-finish';
            }})()""")
            require(result == 'ready', result if result in CHECK_REVERSE_FAILURES else 'check-approach-finish')
        except Refused:
            try:
                self.read(STOP_CHECK_REVERSE)
            except Refused:
                pass
            raise

    def approach_check(self, pinned, *, reverse):
        require(self.reply == 'agent' and (self.width, self.height, self.zoom) == (600, 480, 200)
                and self.step == 'check' and self.frames and self.frames[-1]['name'] == 'check-decision',
                'check-approach-owner')
        self.reverse_check(*reverse)
        try:
            def stable(edges, before=None):
                probe = (f'(() => {{ const evidence = ({pinned}); return {{...evidence, '
                         'displayFrame:window.choiceFrame(), '
                         'keyEdges:window.__wordApproachObservation?.count()}; })()')

                position = before['viewport'][3] if before else None

                def observe():
                    nonlocal position
                    value = self.read(probe)
                    require(type(value) is dict and type(value.get('state')) is str, 'settle-target-changed')
                    state = value['state']
                    require(state == 'ready', state if state in REASONS else 'settle-target-changed')
                    count = value.get('keyEdges')
                    value = {key: fact for key, fact in value.items() if key != 'keyEdges'}
                    require(type(count) is int and max(0, edges - 2) <= count <= edges, 'check-approach-input')
                    if before is not None:
                        check_approach_motion(before, value)
                        scroll = value['viewport'][3]
                        require(scroll >= position, 'settle-scroll-reversed')
                        position = scroll
                    if count != edges:
                        value['state'] = 'settle-viewport-changed'
                    return value

                return self.settle_observations(observe, after=before, direction='Down' if before else None,
                                                distinct_frames=True)

            value = stable(0)
            for count in range(24):
                if value['edge'] == 'fits':
                    break
                require(value['edge'] == 'below', 'check-approach-edge')
                require(self.keys + self.pointers + 1 < MAX_INPUT, 'input')
                require(self.read('window.__wordApproachObservation?.begin() === true') is True,
                        'check-approach-input')
                self.key('Down', pinned=pinned, expected=value)
                value = stable(2 * (count + 1), value)
            require(value['edge'] == 'fits', 'check-approach-limit')
        except Refused:
            try:
                self.read(STOP_CHECK_APPROACH)
            except Refused:
                pass
            raise
        require(self.read(STOP_CHECK_APPROACH) is True, 'check-approach-input')
        return value

    def click(self, expression, pinned, before):
        require(self.keys + self.pointers < MAX_INPUT and self.pointers < journey.POINTERS[self.reply], 'input')
        arm = pointer_script(self.reply, self.step)
        point_probe = """(() => {
            const e = (%s);
            if (!e || !e.isConnected || e === document.activeElement) return null;
            const r = e.getBoundingClientRect();
            const x = Math.floor((r.left + r.right) / 2), y = Math.floor((r.top + r.bottom) / 2);
            return e.contains(document.elementFromPoint(x, y)) ? [x, y] : null;
        })()""" % expression
        def check_pinned():
            current = self.read(pinned)
            require(type(current) is dict and type(current.get('state')) is str, 'pointer-target-changed')
            state = current['state']
            require(state == 'ready', state if state in ('pointer-document-focus', 'pointer-owner-lost',
                    'pointer-selection') else 'pointer-focus' if state == 'settle-focus-lost' else 'pointer-target-changed')
            require(current == before, 'pointer-target-changed')

        check_pinned()
        point = self.read(point_probe)
        require(valid_point(point, self.width, self.height), 'pointer-target-changed')
        origin = self.surface.get_window().get_origin()
        require(len(origin) == 3 and origin[0], 'ownership')
        self.xdo('mousemove', str(origin[1] + point[0]), str(origin[2] + point[1]), reason='input')
        try:
            settled = self.settle(pinned)
        except Refused as failure:
            reason = str(failure)
            if reason == 'settle-focus-lost':
                raise Refused('pointer-focus') from None
            if reason in ('settle-target-changed', 'settle-target-missing', 'settle-target-disabled',
                          'settle-viewport-changed', 'settle-hidden-edge', 'settle-obscured-center'):
                raise Refused('pointer-target-changed') from None
            raise
        require(settled == before and self.read(point_probe) == point, 'pointer-target-changed')
        require(self.read(arm, POINTER_WORLD) is True, 'pointer-arm')
        check_pinned()
        require(self.read(point_probe) == point, 'pointer-target-changed')
        self.owner()
        require(self.surface.get_window().get_origin() == origin, 'ownership')
        self.xdo('click', '1', reason='pointer-incomplete')
        self.pointers += 1
        self.owner()
        result = self.read(FINISH_POINTER, POINTER_WORLD)
        require(type(result) is str and result in ('no-focus', 'opener-transfer'), result if result in (
            'pointer-target-changed', 'pointer-sequence', 'pointer-focus',
            'pointer-incomplete', 'pointer-extra-activation', 'pointer-document-focus', 'pointer-opener-focus',
            'pointer-other-focus', 'pointer-owner-lost', 'pointer-body-transition', 'pointer-selection',
        ) else 'pointer-incomplete')
        self.pointer_paths.append(result)

    def frame_facts(self, predicate, layout, *, focus_role):
        self.owner()
        xid = str(self.surface.get_window().get_xid())
        require(self.xdo('getwindowpid', xid, reason='ownership') == f'{os.getpid()}\n'.encode('ascii'),
                'ownership')
        geometry = self.xdo('getwindowgeometry', '--shell', xid, reason='ownership').splitlines()
        require(f'WIDTH={self.width}'.encode('ascii') in geometry
                and f'HEIGHT={self.height}'.encode('ascii') in geometry
                and self.view.get_settings().get_property('zoom-text-only') is True
                and self.view.get_zoom_level() == self.zoom / 100
                and self.gtk.Settings.get_default().get_property('gtk-application-prefer-dark-theme') is self.dark,
                'ownership')
        frame_edge = journey.expression('controlEdge(active)')
        observed = self.read('(() => { const facts = (() => {' + FOCUS_FACTS + '})();'
                             'const active = document.activeElement, rect = active?.getBoundingClientRect();'
                             'const edges = rect ? [rect.left, rect.top, rect.right, rect.bottom, scrollX, scrollY] : null;'
                             'return [facts, window.choiceNodes(active), (' + predicate + '), edges, ('
                             + (layout or 'null') + '), window.choiceFrame(), (' + frame_edge + ')]; })()')
        require(type(observed) is list and len(observed) == 7, 'settle-frame-state')
        facts, identity, precise, edges, details, display_frame, classified_edge = observed
        require(type(display_frame) is int and display_frame >= 0, 'settle-frame-state')
        require(type(facts) is dict and facts.get('focus') == focus_role and
                type(identity) is int and identity > 0, 'settle-focus-lost')
        if layout is not None:
            require(type(details) is dict and type(details.get('state')) is str, 'settle-frame-state')
            kind = details['state']
            if kind != 'ready':
                require(kind in PENDING_LAYOUT, kind if kind in REASONS else 'settle-frame-state')
                return {'state': kind, 'identity': identity, 'displayFrame': display_frame}
            if details.get('arrow') is not None:
                # The earlier stable result must not fall out of view after the
                # same bounded arrow is dispatched. Do not send a rescue key.
                raise Refused('settle-scroll-overshoot')
        if classified_edge != 'ready':
            require(classified_edge in PENDING_LAYOUT or classified_edge == 'settle-page-overflow',
                    'settle-frame-state')
            return {'state': classified_edge, 'identity': identity, 'displayFrame': display_frame}
        if not facts['focusWithin']:
            return {'state': 'settle-hidden-edge', 'identity': identity, 'displayFrame': display_frame}
        if not facts['focusUnobscured']:
            return {'state': 'settle-obscured-center', 'identity': identity, 'displayFrame': display_frame}
        require(precise is True and valid_frame(facts, self.width, self.height, self.dark), 'settle-frame-state')
        return {'state': 'ready', 'identity': identity, 'facts': facts, 'edges': edges,
                'details': details, 'displayFrame': display_frame}

    def frame(self, name, predicate, *, layout=None):
        from frames import clean, MAX_FILE
        expected = journey.FRAMES[self.reply]
        require(len(self.frames) < len(expected) and name == expected[len(self.frames)], 'snapshot')
        self.phase(name)
        identity = None
        probe, movement, reached = layout if layout is not None else (None, None, None)
        after, direction = movement if movement is not None else (None, None)
        reached_scroll = reached['viewport'][3] if movement is not None else None

        def observe():
            nonlocal identity
            value = self.frame_facts(predicate, probe, focus_role=FRAME_FOCUS[name])
            require(identity in (None, value['identity']), 'settle-target-changed')
            identity = value['identity']
            return value

        before = self.settle_observations(observe, after=after, direction=direction,
                                          distinct_frames=True, reached_scroll=reached_scroll)
        wk = self.webkit
        surface = self.async_result(
            lambda cancel, done: self.view.get_snapshot(wk.SnapshotRegion.VISIBLE, wk.SnapshotOptions.NONE,
                                                        cancel, done, None),
            lambda obj, operation: obj.get_snapshot_finish(operation), 'snapshot-image')
        require(surface is not None and surface.get_width() == self.width and surface.get_height() == self.height,
                'snapshot-image')
        final = observe()
        final.pop('displayFrame')
        require(final == before, 'snapshot-viewport-changed')
        out = io.BytesIO()
        try:
            surface.write_to_png(out)
            require(out.tell() <= MAX_FILE, 'snapshot-image')
            data = clean(out.getvalue(), self.width, self.height)
        except Exception:
            raise Refused('snapshot-image') from None
        self.owner()
        self.output.put(name + '.png', data)
        self.frames.append({'name': name, **{key: before['facts'][key] for key in
                            ('focus', 'focusWithin', 'focusUnobscured', 'scrollX', 'scrollY')}})

    def close(self):
        if self.surface is not None:
            self.surface.destroy()
            self.surface = None
        if self.root is not None:
            os.close(self.root)
            self.root = None


def arrow_progress(before, after, direction):
    prior, current = before.get('viewport'), after.get('viewport')
    require(type(prior) is list and type(current) is list and len(prior) == len(current) == 4
            and prior[:3] == current[:3] and direction in ('Up', 'Down'), 'settle-viewport-changed')
    change = current[3] - prior[3]
    if change == 0:
        require(before == after, 'settle-viewport-changed')
        return False
    require((change > 0) == (direction == 'Down'), 'settle-scroll-reversed')
    require(abs(change) <= 64, 'settle-scroll-distance')
    for key in ('box', 'resultBox'):
        old, new = before.get(key), after.get(key)
        require(type(old) is list and type(new) is list and len(old) == len(new) == 4
                and abs(old[0] - new[0]) <= 1 and abs(old[2] - new[2]) <= 1
                and abs(old[1] - new[1] - change) <= 1 and abs(old[3] - new[3] - change) <= 1,
                'settle-viewport-changed')
    return True


def check_approach_motion(before, after):
    require(before['edge'] == 'below' and after.get('edge') in ('below', 'fits'), 'check-approach-edge')
    for key in ('identity', 'owner', 'selection'):
        require(before[key] == after.get(key), 'settle-target-changed')
    previous = before['viewport']
    current = after.get('viewport')
    require(type(current) is list and len(current) == 4 and previous[:3] == current[:3],
            'settle-viewport-changed')
    change = current[3] - previous[3]
    for key in ('box', 'resultBox'):
        left, top, right, bottom = before[key]
        rect = after.get(key)
        require(type(rect) is list and len(rect) == 4 and
                (rect[0], rect[2]) == (left, right) and
                rect[3] - rect[1] == bottom - top and
                abs(top - rect[1] - change) <= 1 / 64 and abs(bottom - rect[3] - change) <= 1 / 64,
                'settle-viewport-changed')


def valid_point(point, width, height):
    return (type(point) is list and len(point) == 2 and all(type(value) is int for value in point)
            and 0 <= point[0] < width and 0 <= point[1] < height)


def valid_frame(value, width, height, dark):
    return (type(value) is dict and value.keys() == {'width', 'height', 'dark', 'focus', 'focusWithin',
                                                     'focusUnobscured', 'scrollX', 'scrollY'}
            and type(value['width']) is int and value['width'] == width
            and type(value['height']) is int and value['height'] == height and value['dark'] is dark
            and value['focus'] in FOCUS and value['focusWithin'] is True and value['focusUnobscured'] is True
            and all(type(value[key]) is int and 0 <= value[key] <= 100_000 for key in ('scrollX', 'scrollY')))


BRIDGE_START = ('get_today', 'open_saved_goal_entry')
BRIDGE_PASSIVE = frozenset({
    'list_goal_campaign_shortlist', 'get_goal_browser_listings', 'list_goal_manual_listings', 'list_goal_vacancies',
    'plugin:event|listen', 'get_goal_search', 'return_to_goal_search',
})
BRIDGE_ROUTE = ('manage_goal_packet_candidate', 'manage_goal_packet_candidate', 'list_career_documents',
                'list_campaign_document_packets', 'list_profile_facts', 'list_career_documents',
                'list_campaign_materials', 'read_campaign_cv_draft', 'read_campaign_cv_draft')
BRIDGE_TAIL = {
    'direct': (*BRIDGE_ROUTE, 'present_campaign_cv_draft_export', 'save_campaign_cv_draft_export'),
    'agent': (*BRIDGE_ROUTE, 'check_campaign_cv_draft_export'),
}
BRIDGE_IDENTITY = {key: f'00000000-0000-4000-8000-{number:012d}' for key, number in
                   (('goalId', 203), ('campaignId', 201), ('assessmentId', 202), ('draftId', 209),
                    ('operationId', 242), ('fileVersionId', 851))}
BRIDGE_IDENTITY.update(revision=2, reviewDigest='a' * 64)


def valid_bridge(value, reply, outcome):
    counters = {'draftReads': 2, 'reviews': int(reply == 'direct'), 'saves': int(reply == 'direct'),
                'checks': int(reply == 'agent')}
    if (reply not in BRIDGE_TAIL or type(value) is not dict or
            value.keys() != {'phase', 'failed', 'firstRefusal', 'calls', 'outcome', 'identity', *counters} or
            value['phase'] != reply or value['failed'] is not False or value['firstRefusal'] is not None or
            value['outcome'] != outcome or
            any(type(value[name]) is not int or value[name] != count for name, count in counters.items())):
        return False
    identity = value['identity']
    if (type(identity) is not dict or identity.keys() != BRIDGE_IDENTITY.keys() or
            any(type(identity[key]) is not type(expected) or identity[key] != expected
                for key, expected in BRIDGE_IDENTITY.items())):
        return False
    calls = value['calls']
    end_of_entry = 12 if reply == 'agent' else 9
    if (type(calls) is not list or len(calls) != end_of_entry + len(BRIDGE_TAIL[reply]) or
            any(type(command) is not str for command in calls) or tuple(calls[:2]) != BRIDGE_START or
            frozenset(calls[2:9]) != BRIDGE_PASSIVE or tuple(calls[end_of_entry:]) != BRIDGE_TAIL[reply]):
        return False
    if reply == 'agent':
        # The goal's passive event teardown starts before the Agent mounts.
        # Its bridge call may settle alongside the two independent Agent reads.
        entry = calls[9:end_of_entry]
        return entry.count('plugin:event|unlisten') == 1 and [
            command for command in entry if command != 'plugin:event|unlisten'
        ] == ['get_goal_agent_session', 'get_goal_agent_choices']
    return True


def main(args):
    stage, reason, output, window = 'startup', 'unexpected', None, None
    complete = False
    try:
        require(len(args) == 4, 'environment')
        product, size, method, reply = args
        require(product == 'campaign' and size in VIEWPORTS and method in ('keyboard', 'pointer')
                and reply in journey.OUTCOMES and os.getuid() != 0
                and os.environ.get('GDK_BACKEND') in (None, 'x11')
                and 'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS' not in os.environ, 'environment')
        output = Output()
        output.status(stage, 'pending')
        stage = 'load-renderer'
        with Path(__file__).with_name('peer.js').open('rb') as script:
            text = script.read(128 * 1024 + 1)
        require(0 < len(text) <= 128 * 1024, 'assets')
        peer = 'window.wordVisitPhase = ' + json.dumps(reply) + ';\n' + text.decode('utf-8')
        try:
            modules = gtk_modules()
        except (ImportError, ValueError, RuntimeError):
            raise Refused('gtk') from None
        window = Window(modules, output, size, peer, reply)
        outcome = journey.visit(window, reply, method == 'pointer')
        bridge = window.read('window.wordVisit.inspect()')
        require(outcome == journey.OUTCOMES[reply] and tuple(frame['name'] for frame in window.frames) == journey.FRAMES[reply]
                and window.pointers == (journey.POINTERS[reply] if method == 'pointer' else 0)
                and len(window.pointer_paths) == window.pointers and valid_bridge(bridge, reply, outcome), 'export')
        gtk, wk = window.gtk, window.webkit
        version = lambda lib: '.'.join(str(part()) for part in
                                      (lib.get_major_version, lib.get_minor_version, lib.get_micro_version))
        value = {'schema': 'word-file-return-v1', 'product': product, 'size': size, 'method': method,
                 'reply': reply, 'outcome': outcome, 'viewport': {'width': window.width, 'height': window.height},
                 'dark': window.dark, 'zoomPercent': window.zoom, 'versions': {'gtk': version(gtk), 'webkit': version(wk)},
                 'frames': window.frames, 'keyCount': window.keys, 'pointerCount': window.pointers,
                 'pointerPaths': window.pointer_paths, 'bridge': bridge}
        window.close()
        output.put('result.json', json_line(value))
        output.status('finished', 'success')
        complete = True
        return 0
    except Refused as failure:
        if failure.args and failure.args[0] in REASONS:
            reason = failure.args[0]
    except (OSError, ValueError, TypeError, RuntimeError):
        pass
    finally:
        if window is not None:
            try:
                window.close()
            except (OSError, RuntimeError):
                pass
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
                try:
                    output.close()
                except OSError:
                    pass
    return 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
