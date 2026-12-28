"""Compare both saved attempts and the approved application by physical keyboard."""
import ctypes
import json
import os
import subprocess
import sys
import time

# A name is a Tab destination, + means Return, - means reverse Tab.
# Each frame has one exact path plus only the bounded variations below.
FOLLOWUP = ('kind', 'note', 'save', 'date', 'next', 'remind', 'back')
PLAN = {
    'applications': ('navToday', 'navSettings', 'create', 'inbox', 'listings', 'applications'),
    'list': ('+heading',),
    'earlier': ('sent', 'unconfirmed'),
    'unconfirmed': ('+heading',),
    'outcome': (),
    'reviewed-version': (),
    'draft': ('open', 'kind', 'note', '=a', '=s', '=k'),
    'opener': ('-kind', '-open'),
    'pending': ('+review',),
    'failed': (),
    'retry': ('close', 'retry'),
    'retry-pending': ('+review',),
    'approved': (),
    'approval': (),
    'message': (),
    'cv-summary': ('close', 'cv'),
    'cv-open': ('+cv',),
    'first': (),
    'blank': (),
    'passage': (),
    'cv-digest': (),
    'letter-summary': ('letter',),
    'letter-open': ('+letter',),
    'letter-start': (),
    'letter-end': (),
    'letter-digest': (),
    'close': ('-cv', '-close'),
    'closed': ('+open',),
    'retained': ('kind', 'note'),
    'continued': ('=a',),
    'reopen': ('-kind', '-open'),
    'moving': ('+review',),
    'moved-pending': ('close',),
    'moved': (),
    'restored': ('+open',),
    'closing': ('+review',),
    'closing-pending': ('close',),
    'dismissed': ('+open',),
    'late': (),
    'earlier-back': FOLLOWUP,
    'earlier-return': ('+unconfirmed',),
    'later': ('-sent',),
    'sent': ('+heading',),
    'confirmed': (),
    'submitted-version': (),
    'receipt': (),
    'sent-back': FOLLOWUP,
    'sent-return': ('+sent',),
}
READING = {'outcome': 'delivery', 'reviewed-version': 'version', 'approval': 'approved', 'message': 'message',
           'first': 'first', 'blank': 'blank', 'passage': 'long', 'cv-digest': 'cvDigest',
           'letter-start': 'letterStart', 'letter-end': 'letterEnd', 'letter-digest': 'letterDigest',
           'confirmed': 'delivery', 'submitted-version': 'version', 'receipt': 'receipt'}
RETURN_PHASES = tuple(name for name, actions in PLAN.items() if actions and actions[0].startswith('-'))
FRAMES = tuple(PLAN)
PHASES = ('today', *FRAMES)
SCOPES = {'original': FRAMES[:FRAMES.index('draft')] + FRAMES[FRAMES.index('earlier-back'):], 'changed': FRAMES}
KEYS = ('Tab', 'Return', 'shift+Tab', 'Up', 'Down', 'a', 's', 'k')
MAX_KEYS = 100
MAX_EVENTS = 250
EXTRA_READINGS = 11
TALL_CASE = ('changed', 'doubled-dark')
MAX_DATE_TABS = 4

# Frame -> (required outgoing owner, resulting phase, total commands).
ACTIVATIONS = {
    'list': ('applications', 'list', 2), 'unconfirmed': ('unconfirmed', 'unconfirmed', 3),
    'pending': ('open', 'pending', 4), 'retry-pending': ('retry', 'pending', 5),
    'cv-open': ('cv', 'cv', 5), 'letter-open': ('letter', 'both', 5), 'closed': ('close', 'unconfirmed', 5),
    'moving': ('open', 'pending', 6), 'restored': ('close', 'unconfirmed', 6),
    'closing': ('open', 'pending', 7), 'dismissed': ('close', 'unconfirmed', 7),
    'earlier-return': ('back', 'list', 4), 'sent': ('sent', 'sent', 5), 'sent-return': ('back', 'list', 6),
}
REPLIES = {'failed': ('pending', 'failed', 4), 'approved': ('pending', 'approved', 5),
           'moved': ('pending', 'approved', 6), 'late': ('unconfirmed', 'unconfirmed', 7)}
READER = {'pending': (), 'failed': ('retry',), 'approved': ('cv', 'letter'),
          'cv': ('cv', 'letter'), 'both': ('cv', 'letter')}
ROUTE = {'today': 'today', 'list': 'list', 'sent': 'detail', 'unconfirmed': 'detail',
         **dict.fromkeys(READER, 'detail')}


def names(scope, phase):
    if phase == 'today':
        return {'heading', *PLAN['applications'], 'profile', 'draft', 'directions'}
    if phase == 'list':
        return {'heading', 'sent', 'unconfirmed', 'todayBack'}
    controls = {'heading', *FOLLOWUP}
    if phase in READER:
        controls.update(('review', 'close', *READER[phase]))
    elif scope == 'changed':
        controls.add('open')
    return controls


def actions(scope, frame):
    if frame == 'sent-back' and scope == 'changed':
        return ('open', *FOLLOWUP)
    return PLAN[frame]


def movement(action):
    if action.startswith('='):
        return action[1:], 'note'
    return {'+': 'Return', '-': 'shift+Tab'}.get(action[0], 'Tab'), action.lstrip('+-')


def key_limit(scope, appearance):
    return MAX_KEYS + (EXTRA_READINGS if (scope, appearance) == TALL_CASE else 0)


def within_budget(keys, scope, appearance):
    # Charge the extra allowance only to reading, wherever the arrows occur.
    # Final navigation can follow a long passage without gaining any extra Tabs.
    if len(keys) > key_limit(scope, appearance) or any(key not in KEYS for key in keys):
        return False
    expected = [movement(action)[0] for frame in SCOPES[scope] for action in actions(scope, frame)]
    expected.extend(['Tab'] * MAX_DATE_TABS * sum('date' in actions(scope, frame) for frame in SCOPES[scope]))
    if any(keys.count(key) > expected.count(key) for key in KEYS if key not in ('Up', 'Down')):
        return False
    return 2 * len(keys) + keys.count('Return') + 2 * keys.count('shift+Tab') <= MAX_EVENTS


def checkpoints(scope):
    phase, owner, count = 'today', 'body', 1
    for frame in SCOPES[scope]:
        if frame in ACTIVATIONS:
            _, phase, count = ACTIVATIONS[frame]
            if scope == 'changed' and frame in ('earlier-return', 'sent', 'sent-return'):
                count += 4
        if frame in REPLIES:
            _, phase, count = REPLIES[frame]
        if actions(scope, frame):
            owner = movement(actions(scope, frame)[-1])[1]
        yield frame, (phase, owner, count)


STEPS = {scope: dict(checkpoints(scope)) for scope in SCOPES}
PHASE = {scope: {name: row[0] for name, row in steps.items()} for scope, steps in STEPS.items()}
FOCUS = {scope: {name: row[1] for name, row in steps.items()} for scope, steps in STEPS.items()}
REVERSE_KEYS = ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab')
REVERSE_FAILURES = ('changed-call', 'event-count', 'time', 'trust-focus', 'owner', 'activation',
                    'post-capture-trace', 'final-gestures')
REVERSE_FLAGS = (('control', 'control'), ('alt', 'alt'), ('meta', 'meta'), ('altGraph', 'alt-graph'),
                 ('repeat', 'repeat'), ('composing', 'composing'))
POSITIONAL_REVERSE_FAILURES = ('changed-call', 'time', 'trust-focus', 'modifiers', 'key-name',
                               'physical-code', 'key-code', 'edge-order', 'owner', 'shift',
                               *(reason for _, reason in REVERSE_FLAGS))
RELEASE_CODES = {0: 'released', 81: 'keys', 82: 'mask', 83: 'unavailable'}
RELEASE_REASONS = tuple(f'reverse-release-{reason}-4' for reason in ('unavailable', 'keys', 'mask', 'trace'))
REVERSE_REASONS = tuple('reverse-' + reason for reason in REVERSE_FAILURES) + tuple(
    f'reverse-{reason}-{position}' for reason in POSITIONAL_REVERSE_FAILURES for position in range(1, 5)
) + RELEASE_REASONS
DISPLAY = ':86'
XAUTHORITY = '/visit/home/display.auth'
X11_LIBRARY = '/usr/lib/x86_64-linux-gnu/libX11.so.6'
FONTS = {'light': 16, 'doubled-dark': 32}


def integer(value, low=1, high=4096):
    return type(value) is int and low <= value <= high


def expected_calls(scope):
    listing = ['list_application_followup_history', None]
    calls = [['get_today', None], listing, ['get_application_followup', 'unconfirmed']]
    if scope == 'changed':
        calls.extend(['read_approved_application', tag] for tag in ('crossed', 'retry', 'moved', 'closed'))
    return [*calls, listing.copy(), ['get_application_followup', 'sent'], listing.copy()]


def position(pair):
    return (type(pair) is list and len(pair) == 2 and integer(pair[0], 0, 0)
            and integer(pair[1], 0, 6_400_000))


def owns(ids, label, value):
    if not integer(value):
        return False
    if label not in ids and value not in ids.values():
        ids[label] = value
    return ids.get(label) == value


def control_owner(phase, count, name):
    # The application heading survives list/detail, but the list rows are rebuilt.
    # The editor and opener survive closing the reader. Each new panel owns fresh controls.
    if phase == 'today':
        return 'today.' + name
    if name == 'heading':
        return 'applications.heading'
    if phase == 'list':
        return f'list-{count}.{name}'
    if name in ('review', 'close', 'retry', 'cv', 'letter'):
        return f'reader-{max(count, 5)}.{name}'
    return ('sent.' if phase == 'sent' else 'earlier.') + name


NOTE_STEPS = ('draft', 'departure', 'retained', 'continued')
INSERTIONS = {'aska':'end', 'aask':'start-or-second', 'asak':'middle', 'ask':'unchanged',
              'aak':'replacement', 'aa':'replacement', 'asa':'replacement', 'ak':'replacement', 'a':'replacement'}
NOTE_FAILURES = tuple('note-' + first + '-' + result for first in ('return-range', 'return-direction', 'insertion')
                      for result in (*sorted(set(INSERTIONS.values())), 'caret', 'unverified')
                      if first != 'insertion' or result not in ('end', 'unverified'))


def valid_note(sample, owner):
    return (type(sample) is list and len(sample) == 5 and integer(sample[0]) and sample[0] == owner
            and type(sample[1]) is str and sample[1] in INSERTIONS
            and integer(sample[2], 0, len(sample[1])) and integer(sample[3], sample[2], len(sample[1]))
            and sample[4] in ('none', 'forward', 'backward'))


def valid_notes(proof, scope):
    notes = proof['notes']
    if scope == 'original':
        return notes == []
    if type(notes) is not list or len(notes) != 4:
        return False
    direction = None
    for step, row in zip(NOTE_STEPS, notes, strict=True):
        frame = 'draft' if step == 'departure' else step
        index = FRAMES.index(frame)
        if type(row) is not list or len(row) != 4 or row[0] != step:
            return False
        _, offset, count, sample = row
        if (not integer(offset) or offset != proof['offsets'][index] or not integer(count)
                or count != STEPS[scope][frame][2] or not valid_note(sample, proof['focusIds'][index])):
            return False
        if step == 'continued':
            return sample[1:4] == ['aska', 4, 4]
        direction = direction or sample[4]
        if sample[1:] != ['ask', 3, 3, direction]:
            return False
    return False


def valid_ledger(proof, scope, appearance):
    if (type(scope) is not str or scope not in SCOPES or type(appearance) is not str or appearance not in FONTS
            or type(proof) is not dict or set(proof) != {'keys', 'calls', 'focusIds', 'positions', 'offsets', 'notes'}
            or proof['calls'] != expected_calls(scope) or type(proof['keys']) is not list
            or not integer(len(proof['keys']), 1, key_limit(scope, appearance))
            or not all(type(row) is list and len(row) == 7 for row in proof['keys'])
            or not within_budget([row[0] for row in proof['keys']], scope, appearance)
            or any(type(proof[field]) is not list or len(proof[field]) != len(SCOPES[scope])
                   for field in ('focusIds', 'positions', 'offsets'))):
        return False
    owner, identity, scroll = 'body', None, [0, 0]
    index, ids = 0, {}
    for i, frame in enumerate(SCOPES[scope]):
        phase, focus, count = STEPS[scope][frame]
        end = proof['offsets'][i]
        required = actions(scope, frame)
        if not integer(end, index + len(required), len(proof['keys'])):
            return False
        extra = end - index - len(required)
        if 'date' in required and extra <= MAX_DATE_TABS:
            place = required.index('next')
            required = required[:place] + ('date',) * extra + required[place:]
        elif frame not in READING and extra:
            return False
        direction = None
        for j in range(end - index):
            row = proof['keys'][index]
            key, before, previous, after, current, start, finish = row
            if (not position(start) or not position(finish) or start != scroll or before != owner
                    or not integer(previous) or identity is not None and previous != identity):
                return False
            if index == 0:
                ids['body'] = previous
            if j < len(required):
                if (key, after) != movement(required[j]):
                    return False
                if key == 'Return' and owner != ACTIVATIONS[frame][0]:
                    return False
            else:
                if (key not in ('Up', 'Down') or direction not in (None, key) or after != before
                        or current != previous or (finish[1] - start[1]) * (1 if key == 'Down' else -1) <= 0):
                    return False
                direction = key
            if not owns(ids, control_owner(phase, count, after), current):
                return False
            owner, identity, scroll = after, current, finish
            index += 1
        if (owner != focus or not integer(proof['focusIds'][i]) or proof['focusIds'][i] != identity
                or not position(proof['positions'][i]) or proof['positions'][i] != scroll):
            return False
    return index == len(proof['keys']) and valid_notes(proof, scope)


def reverse_issue(edges, before, after, *, start, end, through=4):
    """Return only the first closed failure of the original physical gesture."""
    if not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000):
        return 'reverse-time'
    if type(edges) is not list or not integer(through, 1, 4):
        return 'reverse-event-count'
    order = [('keydown', ('shift',), 'ShiftLeft', 16, True, before),
             ('keydown', REVERSE_KEYS, 'Tab', 9, True, before),
             ('keyup', REVERSE_KEYS, 'Tab', 9, True, after),
             ('keyup', ('shift',), 'ShiftLeft', 16, False, after)]
    latest = start
    for position, edge in enumerate(edges, 1):
        if type(edge) is dict and edge.get('kind') == 'click':
            return 'reverse-activation'
        if position > through:
            return 'reverse-event-count'
        kind, names, code, number, shift, owner = order[position - 1]
        if type(edge) is not dict or edge.get('kind') != kind:
            return f'reverse-edge-order-{position}'
        if not integer(edge.get('observedAt'), latest, end):
            return f'reverse-time-{position}'
        latest = edge['observedAt']
        if edge.get('trusted') is not True or edge.get('focused') is not True:
            return f'reverse-trust-focus-{position}'
        reported_shift = edge.get('shift')
        if type(reported_shift) is not bool or position != 4 and reported_shift is not shift:
            return f'reverse-shift-{position}'
        for flag, reason in REVERSE_FLAGS:
            if edge.get(flag) is not False:
                return f'reverse-{reason}-{position}'
        # A browser can omit the logical name when a physical field is wrong.
        # Preserve the physical cause before classifying its logical name.
        if edge.get('code') != code:
            return f'reverse-physical-code-{position}'
        if not integer(edge.get('keyCode'), number, number):
            return f'reverse-key-code-{position}'
        if edge.get('key') not in names:
            return f'reverse-key-name-{position}'
        if type(edge.get('identity')) is not int or (edge.get('owner'), edge.get('identity')) != owner:
            return f'reverse-owner-{position}'
    return None if len(edges) == through else 'reverse-event-count'


def x11_release_code():
    """Sample only the private display. Only a fixed exit category leaves this process."""
    if (os.getuid() != 61004 or os.getgid() != 61004 or os.environ.get('DISPLAY') != DISPLAY
            or os.environ.get('XAUTHORITY') != XAUTHORITY):
        return 83
    x11 = ctypes.CDLL(X11_LIBRARY)
    display_t = ctypes.c_void_p
    window_t = ctypes.c_ulong
    point_t = ctypes.c_int
    mask_t = ctypes.c_uint
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XOpenDisplay.restype = display_t
    x11.XDefaultRootWindow.argtypes = [display_t]
    x11.XDefaultRootWindow.restype = window_t
    x11.XQueryKeymap.argtypes = [display_t, ctypes.POINTER(ctypes.c_ubyte)]
    x11.XQueryKeymap.restype = ctypes.c_int
    x11.XQueryPointer.argtypes = [display_t, window_t, *([ctypes.POINTER(window_t)] * 2),
                                  *([ctypes.POINTER(point_t)] * 4), ctypes.POINTER(mask_t)]
    x11.XQueryPointer.restype = ctypes.c_int
    x11.XCloseDisplay.argtypes = [display_t]
    x11.XCloseDisplay.restype = ctypes.c_int

    display = x11.XOpenDisplay(DISPLAY.encode('ascii'))
    if not display:
        return 83
    try:
        keys = (ctypes.c_ubyte * 32)()
        root = x11.XDefaultRootWindow(display)
        returned_root, child = window_t(), window_t()
        root_x, root_y, local_x, local_y = point_t(), point_t(), point_t(), point_t()
        mask = mask_t()
        if x11.XQueryKeymap(display, keys) != 1:
            return 83
        if x11.XQueryPointer(display, root, ctypes.byref(returned_root), ctypes.byref(child),
                             ctypes.byref(root_x), ctypes.byref(root_y), ctypes.byref(local_x),
                             ctypes.byref(local_y), ctypes.byref(mask)) != 1 or returned_root.value != root:
            return 83
        if any(keys):
            return 81
        return 82 if mask.value else 0
    finally:
        x11.XCloseDisplay(display)


def native_release(deadline):
    if os.environ.get('DISPLAY') != DISPLAY or os.environ.get('XAUTHORITY') != XAUTHORITY:
        return 'unavailable'
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        return 'deadline'
    try:
        result = subprocess.run(
            ('/usr/bin/python3', '-ISB', '/visit/check/visit.py', '--read-key-release'),
            env={'DISPLAY': DISPLAY, 'XAUTHORITY': XAUTHORITY, 'LC_ALL': 'C.UTF-8'},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=remaining, check=False,
        )
    except subprocess.TimeoutExpired:
        return 'deadline'
    except OSError:
        return 'unavailable'
    if time.monotonic() >= deadline:
        return 'deadline'
    return RELEASE_CODES.get(result.returncode, 'unavailable')


def unchanged_reverse_trace(before, after):
    if before['observedAt'] > after['observedAt']:
        return False

    def evidence(ledger):
        return json.dumps([ledger[field] for field in ('calls', 'count', 'events')],
                          sort_keys=True, separators=(',', ':'), allow_nan=False)
    try:
        # Distinguish true from 1 even in event fields that the edge predicate
        # does not interpret. The sample clock itself may advance.
        return evidence(before) == evidence(after)
    except (TypeError, ValueError):
        return False


def check_edges(edges, key, before, after, *, start, end):
    """Check the product events, independently of the required live release sample."""
    if key == 'shift+Tab':
        return reverse_issue(edges, before, after, start=start, end=end) is None
    if type(edges) is not list or not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000):
        return False
    if key in ('Up', 'Down') and before == after:
        names, code, number = (key.lower(),), 'Arrow' + key, 38 if key == 'Up' else 40
        order = [(kind, names, code, number, False, before) for kind in ('keydown', 'keyup')]
    elif key in ('a', 's', 'k') and before == after and before[0] == 'note':
        order = [(kind, (key,), 'Key' + key.upper(), ord(key.upper()), False, before)
                 for kind in ('keydown', 'keyup')]
    elif key in ('Return', 'Tab'):
        names, code, number = (('return',), 'Enter', 13) if key == 'Return' else (('tab',), 'Tab', 9)
        order = [('keydown', names, code, number, False, before), ('keyup', names, code, number, False, after)]
    else:
        return False
    latest = start
    for row in edges:
        if (type(row) is not dict or not integer(row.get('observedAt'), latest, end)
                or row.get('trusted') is not True or row.get('focused') is not True
                or any(row.get(flag) is not False for flag in ('control', 'alt', 'meta', 'altGraph', 'repeat', 'composing'))):
            return False
        latest = row['observedAt']
    nonclick = [item for item in edges if item.get('kind') != 'click']
    if len(nonclick) != len(order):
        return False
    for edge, (kind, names, code, number, shift, owner) in zip(nonclick, order, strict=True):
        if (edge.get('kind') != kind or edge.get('key') not in names or edge.get('code') != code
                or not integer(edge.get('keyCode'), number, number) or edge.get('shift') is not shift):
            return False
        if not integer(edge.get('identity')) or (edge.get('owner'), edge.get('identity')) != owner:
            return False
    clicks = [item for item in edges if item.get('kind') == 'click']
    if key == 'Return':
        if len(clicks) != 1:
            return False
        if clicks and (not integer(clicks[0].get('identity')) or not integer(clicks[0].get('detail'), 0, 0) or clicks[0].get('shift') is not False
                       or (clicks[0].get('owner'), clicks[0].get('identity')) != before
                       or edges[0] is not nonclick[0] or edges[1] is not clicks[0]):
            return False
    elif clicks:
        return False
    return True


def matches(state, scope, phase, focus, owners, count):
    route = ROUTE[phase]
    controls = state.get('controls')
    identity = state.get('identity')
    if (state.get('qualified') is not True or state.get('phase') != phase or state.get('route') != route
            or state.get('focus') != focus or not integer(state.get('focused')) or not position(state.get('scroll'))
            or type(identity) is not list or len(identity) != 3 or not all(integer(value) for value in identity)
            or type(controls) is not dict or set(controls) != names(scope, phase)):
        return False
    label = 'today' if phase == 'today' else 'applications'
    if not owns(owners, 'main', identity[0]) or not owns(owners, label + '.root', identity[1]):
        return False
    for name, info in controls.items():
        if (type(info) is not dict or info.get('visible') is not True or info.get('disabled') is not False
                or not owns(owners, control_owner(phase, count, name), info.get('id'))):
            return False
    if identity[2] != controls['heading']['id']:
        return False
    if focus == 'body':
        return phase == 'today' and state['scroll'] == [0, 0] and owns(owners, focus, state['focused'])
    return controls[focus]['id'] == state['focused']


class Journey:
    def __init__(self, ui, scope):
        self.ui = ui
        self.scope = scope
        self.offset = 0
        self.gestures = []
        self.appearance = ui.appearance
        self.plan = expected_calls(scope)
        self.calls = self.plan[:1]
        self.focus_ids = []
        self.clock = 0
        self.owners = {}
        self.positions = []
        self.offsets = []
        self.notes = []
        self.return_issue = None

    def state(self, reason='document'):
        value = self.ui.read('window.applicationVisit?.inspect()')
        self.ui.require(type(value) is dict and value.get('document') is True, reason)
        if reason.startswith('reverse-') and value.get('refused') is True:
            position = reason.rsplit('-', 1)[-1]
            code = {'event-count': 'reverse-event-count', 'call': 'reverse-changed-call'}.get(value.get('failure'), reason)
            if code == 'reverse-changed-call' and position in ('1', '2', '3', '4'):
                code += '-' + position
            self.ui.require(False, code)
        self.ui.require(value.get('refused') is False and value.get('failure') is None, reason)
        return value

    def ready(self, predicate, reason):
        def read():
            state = self.state()
            return state if predicate(state) else None
        return self.ui.until(read, reason, 5)

    def trace(self, *, reverse=False, position=None, after_capture=False):
        def reason(code, indexed=False):
            if not reverse:
                return 'ledger'
            if after_capture:
                return 'reverse-post-capture-trace'
            return f'reverse-{code}-{position}' if indexed and position is not None else f'reverse-{code}'

        value = self.ui.read(f'window.applicationVisit.trace({self.offset})')
        self.ui.require(type(value) is dict and type(value.get('events')) is list
                        and integer(value.get('count'), self.offset, MAX_EVENTS)
                        and value['count'] == self.offset + len(value['events']), reason('event-count'))
        self.ui.require(type(value.get('calls')) is list, reason('changed-call', indexed=True))
        failure = value.get('failure')
        self.ui.require(value.get('refused') is False and failure is None,
                        reason('event-count' if failure == 'event-count' else 'changed-call',
                               indexed=failure != 'event-count'))
        self.ui.require(integer(value.get('observedAt'), self.clock, 120_000_000), reason('time', indexed=True))
        self.clock = value['observedAt']
        return value

    def frozen(self):
        ledger = self.trace()
        self.ui.require(not ledger['events'] and ledger['calls'] == self.calls, 'ledger')
        return ledger

    @staticmethod
    def target(state, focus, disabled=False):
        item = state['controls'].get(focus)
        return bool(item and item['visible'] is True and item['disabled'] is disabled
                    and integer(item['id']) and state['focus'] == focus and state['focused'] == item['id'])

    def observe_note(self, name, state):
        sample = state.get('note')
        self.ui.require(self.scope == 'changed' and self.target(state, 'note')
                        and len(self.notes) < len(NOTE_STEPS) and name == NOTE_STEPS[len(self.notes)]
                        and valid_note(sample, self.owners['earlier.note'])
                        and state['focused'] == sample[0] and state['phase'] == 'unconfirmed'
                        and self.calls == self.plan[:3 if name in ('draft','departure') else 5], 'content')
        self.notes.append([name, len(self.gestures), len(self.calls), sample])
        if name == 'continued':
            result = INSERTIONS[sample[1]]
            if result == 'end' and sample[2:4] != [4, 4]:
                result = 'caret'
            first = self.return_issue or 'insertion'
            self.ui.require(not self.return_issue and result == 'end', f'note-{first}-{result}')
            return
        self.ui.require(sample[1] == 'ask', 'content')
        if name == 'retained':
            if sample[2:4] != [3, 3]:
                self.return_issue = 'return-range'
            elif sample[4] != self.notes[0][3][4]:
                self.return_issue = 'return-direction'
        else:
            self.ui.require(sample[2:4] == [3, 3] and sample == self.notes[0][3], 'content')

    def send(self, key, before, expect, phase, count):
        self.ui.require(integer(before.get('focused')), 'missing-focus')
        keys = [row[0] for row in self.gestures] + [key]
        self.ui.require(within_budget(keys, self.scope, self.appearance), 'gesture-limit')
        start = None
        reverse = key == 'shift+Tab'
        first = (before['focus'], before['focused'])
        if key == 'Return':
            self.ui.require(self.target(before, first[0]), 'target')
        if reverse:
            destination = before['controls'][expect]
            self.ui.require(self.target(before, first[0]) and destination['visible'] is True
                            and destination['disabled'] is False and integer(destination['id']), 'reverse-owner')
            reverse_owners = (first, (expect, destination['id']))

        def preflight():
            nonlocal start
            current = self.state()
            self.ui.require(current == before, 'preflight-changed')
            start = self.frozen()['observedAt']
            if key == 'a' and count == 5:
                self.ui.require(len(self.notes) == 3 and self.notes[-1][3] == current['note']
                                and self.target(current, 'note') and current['note'][1] == 'ask'
                                and self.calls == self.plan[:5], 'target')

        released_trace = None

        def reverse_edge(position):
            nonlocal released_trace
            state = self.state(f'reverse-trust-focus-{position}')
            owner = reverse_owners[0 if position == 1 else 1]
            self.ui.require((state['focus'], state['focused']) == owner and state['controls'] == before['controls']
                            and state['identity'] == before['identity'] and state['route'] == before['route']
                            and state['phase'] == before['phase'] and state['qualified'] is True,
                            f'reverse-owner-{position}')
            ledger = self.trace(reverse=True, position=position)
            self.ui.require(ledger['calls'] == self.calls, f'reverse-changed-call-{position}')
            issue = reverse_issue(ledger['events'], *reverse_owners,
                                  start=start, end=ledger['observedAt'], through=position)
            self.ui.require(issue is None, issue or 'reverse-event-count')
            if position != 4:
                return
            self.ui.owner()
            result = native_release(self.ui.deadline)
            self.ui.require(result != 'deadline', 'reverse-time-4')
            failures = {'keys': 'reverse-release-keys-4', 'mask': 'reverse-release-mask-4'}
            self.ui.require(result == 'released', failures.get(result, 'reverse-release-unavailable-4'))
            self.ui.owner()
            current = self.state('reverse-trust-focus-4')
            self.ui.require(current == state, 'reverse-owner-4')
            repeated = self.trace(reverse=True, position=4)
            self.ui.require(repeated['calls'] == self.calls, 'reverse-changed-call-4')
            issue = reverse_issue(repeated['events'], *reverse_owners, start=start, end=repeated['observedAt'])
            self.ui.require(issue is None, issue or 'reverse-event-count')
            self.ui.require(unchanged_reverse_trace(ledger, repeated), 'reverse-release-trace-4')
            self.ui.require(time.monotonic() < self.ui.deadline, 'reverse-time-4')
            released_trace = repeated

        def checkpoint():
            preflight()
            if reverse and first[0] == 'note' and count == 3:
                self.observe_note('departure', before)

        preflight()
        self.ui.key(key, checkpoint, reverse_edge if reverse else None)
        after = self.state()
        if key == 'Tab' and first[0] == 'date' and expect == 'next' and after['focus'] == 'date':
            # A native date input may expose multiple segments under the same owner.
            expect = 'date'
        self.ui.require(matches(after, self.scope, phase, expect, self.owners, count), 'content')
        if key != 'Return':
            self.ui.require(after['identity'] == before['identity'] and after['controls'] == before['controls']
                            and after['focused'] == before['controls'][expect]['id'], 'focus-order')
        ledger = self.trace(reverse=reverse)
        latest = (after['focus'], after['focused'])
        bounds = {'start': start, 'end': ledger['observedAt']}
        if reverse:
            self.ui.require(released_trace is not None and unchanged_reverse_trace(released_trace, ledger)
                            and latest == reverse_owners[1], 'reverse-release-trace-4')
        else:
            # Browser releases during navigation can belong to the outgoing
            # control. Never accept a third owner or an untrusted activation.
            valid = check_edges(ledger['events'], key, first, latest, **bounds)
            if key == 'Return':
                valid = valid or check_edges(ledger['events'], key, first, first, **bounds)
            self.ui.require(valid, 'ledger')
            self.ui.owner()
            self.ui.require(native_release(self.ui.deadline) == 'released', 'release')
            self.ui.owner()
            repeated = self.trace()
            self.ui.require(after == self.state() and unchanged_reverse_trace(ledger, repeated), 'release')
        self.calls = self.plan[:count]
        self.ui.require(ledger['calls'] == self.calls, 'ledger')
        self.offset = ledger['count']
        self.gestures.append([key, *first, *latest, before['scroll'], after['scroll']])
        return after

    def reply(self, state, name):
        before, phase, count = REPLIES[name]
        focus = FOCUS[self.scope][name]
        self.ui.require(state['phase'] == before and self.target(state, focus) and len(self.calls) == count,
                        'target')
        self.frozen()
        self.ui.require(self.state() == state and self.ui.read('window.applicationVisit.release()') is True, 'release')
        after = self.state()
        self.ui.require(matches(after, self.scope, phase, focus, self.owners, count)
                        and after['identity'] == state['identity'] and after['focused'] == state['focused']
                        and after['scroll'] == state['scroll'], 'content')
        self.frozen()
        return after

    def reading(self, state, name):
        direction = None
        while True:
            self.ui.owner()
            self.frozen()
            data = self.ui.paint_geometry()[1]
            row = data[READING[name]]
            self.ui.require(row and data['scroll'][-2:] == state['scroll'] and self.state() == state, 'geometry')
            _, top, _, bottom = row['box']
            low, high = row['clip'][1], row['clip'][3]
            self.ui.require(bottom - top <= high - low, 'geometry')
            if low <= top and bottom <= high:
                return state
            key = 'Up' if top < low else 'Down'
            self.ui.require(direction in (None, key), 'geometry')
            direction = key
            after = self.send(key, state, state['focus'], state['phase'], len(self.calls))
            delta = after['scroll'][1] - state['scroll'][1]
            self.ui.require(delta > 0 if direction == 'Down' else delta < 0, 'geometry')
            state = after

    def capture(self, name, state):
        focus = FOCUS[self.scope][name]
        self.ui.require(self.target(state, focus), 'target')

        def snapshot(*, after_capture=False):
            self.ui.require(self.state() == state, 'content')
            self.frozen()
            return self.ui.paint_geometry()

        self.ui.frame(name, focus, snapshot)
        self.focus_ids.append(state['focused'])
        self.positions.append(state['scroll'])
        self.offsets.append(len(self.gestures))

    def run(self):
        self.ui.phase('today')
        state = self.ready(lambda value: value.get('qualified') is True, 'route')
        self.ui.require(self.ui.appearance_ready(), 'geometry')
        self.ui.require(matches(state, self.scope, 'today', 'body', self.owners, 1), 'route')
        self.frozen()
        for name in SCOPES[self.scope]:
            self.ui.phase(name)
            phase, _, count = STEPS[self.scope][name]
            if name in REPLIES:
                state = self.reply(state, name)
            for action in actions(self.scope, name):
                key, role = movement(action)
                if key == 'Return':
                    self.ui.require(state['focus'] == ACTIVATIONS[name][0], 'target')
                else:
                    self.ui.require(role in state['controls'], 'focus-order')
                state = self.send(key, state, role, phase, count)
                if role == 'next':
                    for _ in range(MAX_DATE_TABS):
                        if state['focus'] != 'date':
                            break
                        state = self.send(key, state, role, phase, count)
                    self.ui.require(state['focus'] == 'next', 'focus-order')
            if name in READING:
                state = self.reading(state, name)
            if name in ('draft', 'retained', 'continued'):
                self.observe_note(name, state)
            self.capture(name, state)
        self.frozen()
        proof = {'calls': self.calls, 'keys': self.gestures, 'focusIds': self.focus_ids,
                 'positions': self.positions, 'offsets': self.offsets, 'notes': self.notes}
        self.ui.require(valid_ledger(proof, self.scope, self.appearance), 'ledger')
        return proof


def visit(ui, scope):
    ui.require(type(scope) is str and scope in SCOPES and ui.appearance in FONTS, 'environment')
    trip = Journey(ui, scope)
    try:
        return trip.run()
    except Exception as error:
        if trip.return_issue and str(error) not in NOTE_FAILURES:
            ui.require(False, f'note-{trip.return_issue}-unverified')
        raise


if __name__ == '__main__':
    if sys.argv[1:] != ['--read-key-release']:
        sys.exit(83)
    try:
        sys.exit(x11_release_code())
    except (OSError, AttributeError, ValueError):
        sys.exit(83)
