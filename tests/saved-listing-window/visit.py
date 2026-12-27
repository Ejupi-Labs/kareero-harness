"""Visit a linked listing using only physical keys in its original window."""
from collections import Counter
import ctypes
import json
import os
import subprocess
import sys
import time

FRAMES = ('group', 'assess', 'prepare', 'reverse-assess')
SCOPES = {'forward': FRAMES[:3], 'complete': FRAMES}
PHASES = ('today', 'recent', 'recent-empty', 'back', 'earlier-list', 'earlier',
          'earlier-linked', *FRAMES)
KEYS = ('Tab', 'Return', 'shift+Tab')
ROLES = ('recent', 'back', 'toggle', 'earlier', 'group', 'assess', 'prepare', 'other')
INTENTS = ('recent', 'back', 'toggle', 'earlier', 'group')
ACTIONS = (('Return', 'group', 'group'), ('Tab', 'group', 'assess'),
           ('Tab', 'assess', 'prepare'), ('shift+Tab', 'prepare', 'assess'))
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
GOAL_READS = ('list_goal_campaign_shortlist', 'get_goal_browser_listings', 'list_goal_manual_listings',
              'list_goal_vacancies', 'get_goal_search', 'return_to_goal_search')
FONTS = {'light': 16, 'doubled-dark': 32}


def integer(value, low=1, high=4096):
    return type(value) is int and low <= value <= high


def check_calls(calls):
    if type(calls) is not list or not 1 <= len(calls) <= 40:
        return False
    if any(type(row) is not list or len(row) != 2 or type(row[0]) is not str
           or row[1] is not None and (type(row[1]) is not str or row[1] not in ('recent', 'earlier'))
           for row in calls):
        return False
    rows = [tuple(row) for row in calls]
    if rows[0] != ('get_today', None):
        return False
    counts = Counter(rows)
    required = {('get_today', None): 2, ('list_saved_goals', None): 1,
                ('open_saved_goal_entry', 'recent'): 1, ('open_saved_goal_entry', 'earlier'): 1}
    if any(counts[row] != count for row, count in required.items()):
        return False
    markers = [('open_saved_goal_entry', 'recent'), ('get_goal_browser_listings', 'recent'),
               ('list_saved_goals', None), ('open_saved_goal_entry', 'earlier'),
               ('get_goal_browser_listings', 'earlier')]
    if not all(counts[row] == 1 for row in markers):
        return False
    indexes = [rows.index(row) for row in markers]
    if indexes != sorted(indexes) or not indexes[1] < rows.index(('get_today', None), 1) < indexes[2]:
        return False
    live_listener = False
    for index, (command, goal) in enumerate(rows):
        if (command, goal) in required:
            continue
        if command in GOAL_READS and goal in ('recent', 'earlier'):
            start = indexes[0] if goal == 'recent' else indexes[3]
            end = indexes[2] if goal == 'recent' else len(rows)
            if not start < index < end or counts[command, goal] != 1:
                return False
        elif goal is None and command == 'plugin:event|listen' and not live_listener:
            live_listener = True
        elif goal is None and command == 'plugin:event|unlisten' and live_listener:
            live_listener = False
        else:
            return False
    return (live_listener and counts['plugin:event|listen', None] == 2
            and counts['plugin:event|unlisten', None] == 1
            and all(counts[command, goal] == 1 for command in GOAL_READS if command != 'get_goal_search'
                    for goal in ('recent', 'earlier')))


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
            ('/usr/bin/python3', '-ISB', '/visit/check/visit.py', '--read-shift-release'),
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
    if key in ('Return', 'Tab'):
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
        if (edge.get('owner'), edge.get('identity')) != owner:
            return False
    clicks = [item for item in edges if item.get('kind') == 'click']
    if key == 'Return':
        if len(clicks) != 1 and not (before[0] == 'group' and not clicks):
            return False
        if clicks and (not integer(clicks[0].get('detail'), 0, 0) or clicks[0].get('shift') is not False
                       or (clicks[0].get('owner'), clicks[0].get('identity')) != before
                       or edges[0] is not nonclick[0]):
            return False
    elif clicks:
        return False
    return True


def check_gestures(rows, frame_ids, scope):
    if scope not in SCOPES or type(rows) is not list:
        return False
    count = len(SCOPES[scope])
    if not len(INTENTS) + count - 1 <= len(rows) <= 78:
        return False
    returns, forward = [], []
    for row in rows:
        if type(row) is not list or len(row) != 5:
            return False
        key, before, first_id, after, second_id = row
        if key not in KEYS or before not in ROLES or after not in ROLES:
            return False
        if not integer(first_id) or not integer(second_id):
            return False
        if key == 'Return':
            returns.append(before)
        forward.append((key, before, after, first_id, second_id))
    prior = rows[:-1] if scope == 'complete' else rows
    if tuple(returns) != INTENTS or any(row[0] == 'shift+Tab' for row in prior):
        return False
    group, assess, prepare = frame_ids
    pairs = ((group, group), (group, assess), (assess, prepare), (prepare, assess))
    expected = [(key, before, after, ids[0], ids[1])
                for (key, before, after), ids in zip(ACTIONS[:count], pairs[:count], strict=True)]
    return forward[-count:] == expected


class Journey:
    def __init__(self, ui, scope):
        self.ui = ui
        self.scope = scope
        self.offset = 0
        self.gestures = []
        self.original = None
        self.calls = None
        self.shift_release = 'not-requested'

    def state(self, reason='document'):
        value = self.ui.read('window.listingVisit?.inspect()')
        self.ui.require(type(value) is dict and value.get('document') is True, reason)
        if reason.startswith('reverse-') and value.get('refused') is True:
            position = reason.rsplit('-', 1)[-1]
            code = {'event-count': 'reverse-event-count', 'call': 'reverse-changed-call'}.get(value.get('failure'), reason)
            if code == 'reverse-changed-call' and position in ('1', '2', '3', '4'):
                code += '-' + position
            self.ui.require(False, code)
        self.ui.require(value.get('refused') is False, reason)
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

        value = self.ui.read(f'window.listingVisit.trace({self.offset})')
        self.ui.require(type(value) is dict and type(value.get('events')) is list
                        and value.get('count') == self.offset + len(value['events']), reason('event-count'))
        self.ui.require(type(value.get('calls')) is list, reason('changed-call', indexed=True))
        failure = value.get('failure')
        self.ui.require(value.get('refused') is False and failure is None,
                        reason('event-count' if failure == 'event-count' else 'changed-call',
                               indexed=failure != 'event-count'))
        self.ui.require(integer(value.get('observedAt'), 0, 120_000_000), reason('time', indexed=True))
        return value

    def shelf(self, state, focused, expanded, reason='listing'):
        identity = state['identity']
        self.ui.require(state['route'] == 'earlier' and state['group'] == 'linked' and state['count'] == 1
                        and state['listing'] is True and state['expanded'] is expanded
                        and len(identity) == 10 and all(integer(item) for item in identity)
                        and len(set(identity)) == len(identity)
                        and self.original in (None, identity)
                        and state['focus'] == focused and state['controls'][focused]['visible'] is True
                        and state['controls'][focused]['id'] == state['focused'], reason)
        return identity

    def send(self, key, before, *, expect=None):
        start = None
        reverse = key == 'shift+Tab'
        owner_reason = 'reverse-owner' if reverse else 'target'
        reverse_owners = None
        if reverse:
            self.ui.require(self.original is not None, owner_reason)
            reverse_owners = (('prepare', self.original[9]), ('assess', self.original[8]))

        def preflight():
            nonlocal start
            current = self.state('reverse-trust-focus' if reverse else 'document')
            self.ui.require(current == before, owner_reason)
            ledger = self.trace(reverse=reverse)
            self.ui.require(self.calls is None or self.calls == ledger['calls'],
                            'reverse-changed-call' if reverse else 'ledger')
            self.ui.require(not ledger['events'], 'reverse-event-count' if reverse else 'ledger')
            start = ledger['observedAt']

        released_trace = None

        def reverse_edge(role, position):
            nonlocal released_trace
            state = self.state(f'reverse-trust-focus-{position}')
            self.shelf(state, role, True, f'reverse-owner-{position}')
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
            self.shelf(current, 'assess', True, 'reverse-owner-4')
            self.ui.require(current == state, 'reverse-owner-4')
            repeated = self.trace(reverse=True, position=4)
            self.ui.require(repeated['calls'] == self.calls, 'reverse-changed-call-4')
            issue = reverse_issue(repeated['events'], *reverse_owners, start=start, end=repeated['observedAt'])
            self.ui.require(issue is None, issue or 'reverse-event-count')
            self.ui.require(unchanged_reverse_trace(ledger, repeated), 'reverse-release-trace-4')
            self.ui.require(time.monotonic() < self.ui.deadline, 'reverse-time-4')
            released_trace = repeated

        preflight()
        self.ui.key(key, preflight, reverse_edge if reverse else None)
        after = self.state('reverse-trust-focus' if reverse else 'document')
        self.ui.require(integer(before['focused']) and integer(after['focused'])
                        and (expect is None or after['focus'] == expect), owner_reason)
        if reverse:
            self.shelf(after, expect, True, owner_reason)
        trace = self.trace(reverse=reverse)
        owners = ((before['focus'], before['focused']), (after['focus'], after['focused']))
        # During a route activation the release may still belong to the outgoing
        # button if the product moves focus after the physical key sequence.
        bounds = {'start': start, 'end': trace['observedAt']}
        if reverse:
            self.ui.require(trace['calls'] == self.calls, 'reverse-changed-call')
            issue = reverse_issue(trace['events'], *reverse_owners, **bounds)
            self.ui.require(issue is None, issue or 'reverse-event-count')
            self.ui.require(released_trace is not None and unchanged_reverse_trace(released_trace, trace),
                            'reverse-release-trace-4')
            self.ui.require(time.monotonic() < self.ui.deadline, 'reverse-time-4')
            self.shift_release = 'reported-shift' if trace['events'][3]['shift'] else 'reported-up'
        else:
            allowed = check_edges(trace['events'], key, *owners, **bounds)
            if expect is None:
                allowed = allowed or check_edges(trace['events'], key, owners[0], owners[0], **bounds)
            self.ui.require(allowed and (self.calls is None or self.calls == trace['calls']), 'ledger')
        self.offset = trace['count']
        self.gestures.append([key, *owners[0], *owners[1]])
        return after

    def focus(self, role, route):
        seen = set()
        for _ in range(24):
            state = self.state()
            self.ui.require(state['route'] == route and state['controls'].get(role) is not None, 'route')
            if state['focus'] == role:
                self.ui.require(state['controls'][role]['visible'] is True, 'target')
                return state
            self.ui.require(state['focused'] not in seen, 'focus-order')
            seen.add(state['focused'])
            self.send('Tab', state)
        self.ui.require(False, 'focus-order')

    def check_frozen_trace(self, *, reverse=False, after_capture=False):
        trace = self.trace(reverse=reverse, after_capture=after_capture)
        if reverse:
            if after_capture:
                self.ui.require(not trace['events'] and trace['calls'] == self.calls, 'reverse-post-capture-trace')
            else:
                self.ui.require(trace['calls'] == self.calls, 'reverse-changed-call')
                self.ui.require(not any(type(event) is dict and event.get('kind') == 'click'
                                        for event in trace['events']), 'reverse-activation')
                self.ui.require(not trace['events'], 'reverse-event-count')
        else:
            self.ui.require(not trace['events'] and trace['calls'] == self.calls, 'ledger')

    def capture(self, name, role):
        self.ui.phase(name)
        reverse = name == 'reverse-assess'

        def snapshot(*, after_capture=False):
            state = self.state('reverse-trust-focus' if reverse else 'document')
            self.shelf(state, role, True, 'reverse-owner' if reverse else 'listing')
            self.check_frozen_trace(reverse=reverse, after_capture=after_capture)
            return self.ui.read('[window.listingVisit.paint(), window.listingVisit.geometry()]')
        self.ui.frame(name, role, snapshot)

    def run(self):
        self.ui.phase('today')
        self.ready(lambda value: value['route'] == 'today' and value['controls']['recent'], 'route')
        self.ui.require(self.ui.appearance_ready(), 'geometry')
        self.ui.phase('recent')
        self.send('Return', self.focus('recent', 'today'))
        self.ui.phase('recent-empty')
        self.ready(lambda value: value['route'] == 'recent' and value['group'] == 'empty'
                   and value['count'] == 0 and not value['expanded'], 'route')
        self.ui.phase('back')
        self.send('Return', self.focus('back', 'recent'))
        self.ready(lambda value: value['route'] == 'today', 'route')
        self.ui.phase('earlier-list')
        self.send('Return', self.focus('toggle', 'today'))
        self.ready(lambda value: value['controls']['earlier'], 'route')
        self.ui.phase('earlier')
        self.send('Return', self.focus('earlier', 'today'))
        self.ui.phase('earlier-linked')
        self.ready(lambda value: value['route'] == 'earlier' and value['group'] == 'linked'
                   and value['listing'], 'listing')
        closed = self.focus('group', 'earlier')
        self.original = self.shelf(closed, 'group', False)
        self.calls = self.trace()['calls']
        self.ui.require(check_calls(self.calls), 'ledger')
        self.ui.phase('group')
        self.send('Return', closed, expect='group')
        self.capture('group', 'group')
        names = SCOPES[self.scope]
        for (key, before, after), name in zip(ACTIONS[1:len(names)], names[1:], strict=True):
            self.ui.phase(name)
            reverse = name == 'reverse-assess'
            state = self.state('reverse-trust-focus' if reverse else 'document')
            self.shelf(state, before, True, 'reverse-owner' if reverse else 'listing')
            self.send(key, state, expect=after)
            self.capture(name, after)
        complete = self.scope == 'complete'
        if not complete:
            self.shelf(self.state(), 'prepare', True)
        self.check_frozen_trace(reverse=complete, after_capture=True)
        focus_ids = [self.original[index] for index in (3, 8, 9)]
        self.ui.require(check_gestures(self.gestures, focus_ids, self.scope),
                        'reverse-final-gestures' if complete else 'ledger')
        self.ui.require(self.shift_release in (('reported-up', 'reported-shift') if complete else ('not-requested',)),
                        'reverse-final-gestures' if complete else 'ledger')
        return {'calls': self.calls, 'keys': self.gestures, 'focusIds': focus_ids, 'shiftRelease': self.shift_release}


def visit(ui, scope):
    ui.require(type(scope) is str and scope in SCOPES, 'environment')
    return Journey(ui, scope).run()


if __name__ == '__main__':
    if sys.argv[1:] != ['--read-shift-release']:
        sys.exit(83)
    try:
        sys.exit(x11_release_code())
    except (OSError, AttributeError, ValueError):
        sys.exit(83)
