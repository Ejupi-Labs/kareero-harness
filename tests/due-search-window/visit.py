"""Visit one scheduled search from Today using the physical keyboard."""
import ctypes
import json
import os
import subprocess
import sys
import time

# Each named stop is bound to an exact product route and physical focus. No
# original case enters the due-search path or receives a placeholder for it.
COMMON = {'first-page': 'next', 'second-page': 'heading'}
HISTORY = {'history': 'heading', 'history-owner': 'historyRefs',
           'history-back': 'historyBack', 'history-run': 'historyRun', 'resumed': 'runs'}
CANDIDATES = {'candidate-entry': 'candidateEntry', 'candidate-pending': 'heading',
              'candidate-selected': 'heading', 'candidate-back': 'candidateBack',
              'candidate-check': 'candidateCheck', 'candidate-prepare': 'prepare',
              'candidate-reverse-check': 'candidateCheck', 'candidate-reverse-back': 'candidateBack',
              'candidate-return': 'candidateEntry', 'listing-return': 'listing'}
RETURN_PHASES = ('candidate-reverse', 'listing-reverse', 'return-controls', 'return-history')
REVIEW = {'campaign': 'due', 'review': 'heading', 'terms': 'reviewRefs',
          'authorization': 'authorization', 'destination': 'destination', 'request-limits': 'requestLimits',
          'decision': 'run', 'pending': 'run', 'settled': 'run',
          'check-action': 'check', 'checking': 'check', 'checked': 'check', 'listing': 'listing',
          **CANDIDATES, 'back': 'reviewBack', 'returned': 'runs'}
FOCUS = {'original': {**COMMON, 'campaign': 'runs', **HISTORY},
         'changed': {**COMMON, **REVIEW, **HISTORY}}
SCOPES = {key: tuple(value) for key, value in FOCUS.items()}
FRAMES = SCOPES['changed']
PHASES = ('today', 'open-activity', 'advance', 'inspect', 'submit', 'reply',
          'local-read', 'read-answer', 'candidate-open', 'candidate-release', 'candidate-close',
          *RETURN_PHASES, 'return-activity', 'records', *FRAMES)
KEYS = ('Tab', 'Return', 'shift+Tab')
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
    activity, service = 'read_campaign_activity', 'goal_campaign_search'
    route = [['get_today', None], [activity, 'first'], [activity, 'after']]
    if scope == 'changed':
        route.extend([[activity, 'select'], [service, 'status'], [service, 'run_due'],
                      [activity, 'runs'], [activity, 'run_results'], [activity, 'run_results'],
                      [service, 'status'], [service, 'recorded_candidates'], [activity, 'after']])
    return route + [[activity, 'runs'], [activity, 'after']]


# Heading aliases distinguish the three different active regions. We expect
# the *same* activity heading, card and history button when the panel closes.
def movements(scope, appearance='light'):
    def forward(*owners):
        return [('Tab', name) for name in owners]

    moves = [('Return', 'activityTitle'), *forward('activityBack', 'refresh', 'next'),
             ('Return', 'activityTitle'), *forward('activityBack', 'refresh', 'firstPage', 'previous')]
    if scope == 'changed':
        moves += [('Tab', 'due'), ('Return', 'reviewTitle'), *forward('reviewBack', 'reviewRefs', 'authorization', 'destination', 'requestLimits', 'run'),
                  ('Return', 'run'), ('Tab', 'check'),
                  ('primary' if appearance == 'doubled-dark' else 'Return', 'check'),
                  *forward('listing', 'candidateEntry'), ('Return', 'candidateTitle'),
                  *forward('candidateBack', 'candidateCheck', 'prepare'),
                  ('shift+Tab', 'candidateCheck'), ('shift+Tab', 'candidateBack'),
                  ('Return', 'candidateEntry'), ('shift+Tab', 'listing'),
                  ('shift+Tab', 'check'), ('shift+Tab', 'run'),
                  ('shift+Tab', 'requestLimits'), ('shift+Tab', 'destination'),
                  ('shift+Tab', 'authorization'), ('shift+Tab', 'reviewRefs'), ('shift+Tab', 'reviewBack'),
                  ('Return', 'runs')]
    else:
        moves += forward('settings', 'runs')
    return moves + [('Return', 'historyTitle'), *forward('historyRefs', 'historyBack', 'historyUnconfirmed',
                    'historyAll', 'historyRefresh', 'historyRun'), ('shift+Tab', 'historyRefresh'),
                    ('shift+Tab', 'historyAll'), ('shift+Tab', 'historyUnconfirmed'),
                    ('shift+Tab', 'historyBack'), ('Return', 'runs')]


def role(label):
    return 'heading' if label in ('activityTitle', 'reviewTitle', 'candidateTitle', 'historyTitle') else label


def valid_ledger(ledger, scope, appearance='light'):
    if (type(appearance) is not str or appearance not in FONTS or type(scope) is not str or scope not in SCOPES or type(ledger) is not dict
            or ledger.keys() != {'calls', 'keys', 'focusIds'}
            or ledger['calls'] != expected_calls(scope)):
        return False
    rows, focus_ids = ledger['keys'], ledger['focusIds']
    expected = movements(scope, appearance)
    if (type(rows) is not list or not len(expected) < len(rows) <= len(expected) + 24
            or type(focus_ids) is not list or len(focus_ids) != len(SCOPES[scope])
            or not all(integer(value) for value in focus_ids)):
        return False
    owners, initial, last = {}, set(), None
    tabs = len(rows) - len(expected)
    for index, row in enumerate(rows):
        if (type(row) is not list or len(row) != 5 or not integer(row[2]) or not integer(row[4])
                or (last is not None and row[1:3] != last)):
            return False
        key, before, previous, after, current = row
        if index < tabs:
            if (key != 'Tab' or before not in ('heading', 'other') or previous in initial
                    or after != ('activity' if index + 1 == tabs else 'other')):
                return False
            initial.add(previous)
        else:
            if index == tabs:
                if before != 'activity' or previous in initial:
                    return False
                owners['activity'] = previous
            wanted, label = expected[index - tabs]
            if key != wanted or after != role(label) or owners.setdefault(label, current) != current:
                return False
        last = row[3:]
    if len(set(owners.values())) != len(owners) or initial.intersection(owners.values()):
        return False
    headings = {'second-page': 'activityTitle', 'history': 'historyTitle', 'review': 'reviewTitle',
                'candidate-pending': 'candidateTitle', 'candidate-selected': 'candidateTitle'}
    return focus_ids == [owners[headings.get(name, target)] for name, target in FOCUS[scope].items()]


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


def primary_check_edges(edges, owner, point, *, start, end):
    """Match the single button press, release and activation to the checked center."""
    if (type(edges) is not list or len(edges) != 3 or owner[0] != 'check' or not integer(owner[1])
            or not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000)
            or not integer(point[0], 0, 599) or not integer(point[1], 0, 479)):
        return False
    latest = start
    for edge, kind, buttons in zip(edges, ('mousedown', 'mouseup', 'click'), (1, 0, 0), strict=True):
        if (type(edge) is not dict or edge.get('kind') != kind
                or not integer(edge.get('observedAt'), latest, end)
                or any(edge.get(key) is not True for key in ('trusted', 'focused', 'controlFocus'))
                or any(edge.get(key) is not False for key in ('shift', 'control', 'alt', 'meta', 'altGraph', 'repeat', 'composing'))
                or not integer(edge.get('identity')) or (edge.get('owner'), edge.get('identity')) != owner
                or not integer(edge.get('button'), 0, 0) or not integer(edge.get('buttons'), buttons, buttons)
                or not integer(edge.get('detail'), 1, 1)
                or not integer(edge.get('clientX'), point[0], point[0])
                or not integer(edge.get('clientY'), point[1], point[1])):
            return False
        latest = edge['observedAt']
    return True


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
        self.saved = None
        self.reverse_ids = {}

    def state(self, reason='document'):
        value = self.ui.read('window.dueVisit?.inspect()')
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

        value = self.ui.read(f'window.dueVisit.trace({self.offset})')
        self.ui.require(type(value) is dict and type(value.get('events')) is list
                        and value.get('count') == self.offset + len(value['events']), reason('event-count'))
        self.ui.require(type(value.get('calls')) is list, reason('changed-call', indexed=True))
        failure = value.get('failure')
        self.ui.require(value.get('refused') is False and failure is None,
                        reason('event-count' if failure == 'event-count' else 'changed-call',
                               indexed=failure != 'event-count'))
        self.ui.require(integer(value.get('observedAt'), 0, 120_000_000), reason('time', indexed=True))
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

    def send(self, key, before, *, expect=None, add=0):
        self.ui.require(integer(before['focused']) and len(self.gestures) < 70, 'target')
        start = None
        reverse = key == 'shift+Tab'
        first = (before['focus'], before['focused'])
        if key == 'Return':
            self.ui.require(self.target(before, first[0]), 'target')
        if reverse:
            review_edges = {'candidateEntry': 'listing', 'listing': 'check', 'check': 'run', 'run': 'requestLimits', 'requestLimits': 'destination',
                            'destination': 'authorization', 'authorization': 'reviewRefs', 'reviewRefs': 'reviewBack'}
            history_edges = {'historyRun': 'historyRefresh', 'historyRefresh': 'historyAll',
                             'historyAll': 'historyUnconfirmed', 'historyUnconfirmed': 'historyBack'}
            review = before.get('route') == 'review' and self.scope == 'changed' and before.get('progress') == (
                'unconfirmed' if self.appearance == 'doubled-dark' else 'completed') and before.get('qualified', {}).get('review') is True
            history = before.get('route') == 'history' and before.get('qualified', {}).get('history') is True
            candidates = self.scope == 'changed' and before.get('route') == 'candidates' and (
                before.get('candidatePhase') == 'eligible' and before.get('qualified', {}).get('candidates') is True)
            allowed = review_edges if review else history_edges if history else {}
            if candidates:
                allowed = {'prepare': 'candidateCheck', 'candidateCheck': 'candidateBack'}
            destination = before['controls'].get(expect)
            self.ui.require(first[0] in allowed and expect == allowed[first[0]] and destination
                            and destination['visible'] and destination['disabled'] is (expect == 'run') and integer(destination['id'])
                            and self.reverse_ids.get(first[0]) == first[1]
                            and self.reverse_ids.get(expect) == destination['id'], 'reverse-owner')
            reverse_owners = (first, (expect, destination['id']))

        def preflight():
            nonlocal start
            self.ui.require(self.state() == before, 'target')
            start = self.frozen()['observedAt']

        released_trace = None

        def reverse_edge(position):
            nonlocal released_trace
            state = self.state(f'reverse-trust-focus-{position}')
            owner = reverse_owners[0 if position == 1 else 1]
            self.ui.require((state['focus'], state['focused']) == owner and state['controls'] == before['controls']
                            and state['identity'] == before['identity'] and state['route'] == before['route']
                            and state['progress'] == before['progress'] and state['qualified'] == before['qualified']
                            and state.get('candidatePhase') == before.get('candidatePhase')
                            and state.get('checkProgress') == before.get('checkProgress')
                            and state.get('historyOutcome') == before.get('historyOutcome'), f'reverse-owner-{position}')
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

        point = None
        if key == 'primary':
            self.ui.require(self.appearance == 'doubled-dark' and self.scope == 'changed' and
                            self.target(before, 'check') and expect == 'check' and add == 2, 'target')

            def approve_center():
                nonlocal point
                left, top, right, bottom = self.ui.read('window.dueVisit.geometry().check.box')
                point = ((left + right) // 128, (top + bottom) // 128)
                preflight()
                return True

            self.ui.primary_check(approve_center)
        else:
            preflight()
            self.ui.key(key, preflight, reverse_edge if reverse else None)
        after = self.state()
        self.ui.require(integer(after['focused']) and (expect is None or after['focus'] == expect), 'target')
        ledger = self.trace(reverse=reverse)
        latest = (after['focus'], after['focused'])
        bounds = {'start': start, 'end': ledger['observedAt']}
        if reverse:
            self.ui.require(released_trace is not None and unchanged_reverse_trace(released_trace, ledger)
                            and latest == reverse_owners[1], 'reverse-release-trace-4')
        else:
            # Browser releases during navigation can belong to the outgoing
            # control. Never accept a third owner or an untrusted activation.
            if key == 'primary':
                valid = point is not None and latest == first and primary_check_edges(
                    ledger['events'], first, point, **bounds)
            else:
                valid = check_edges(ledger['events'], key, first, latest, **bounds)
            if key == 'Return' and add:
                valid = valid or check_edges(ledger['events'], key, first, first, **bounds)
            self.ui.require(valid, 'ledger')
            self.ui.owner()
            self.ui.require(native_release(self.ui.deadline) == 'released', 'release')
            self.ui.owner()
            repeated = self.trace()
            self.ui.require(after == self.state() and unchanged_reverse_trace(ledger, repeated), 'release')
        self.calls = self.plan[:len(self.calls) + add]
        self.ui.require(ledger['calls'] == self.calls, 'ledger')
        self.offset = ledger['count']
        self.gestures.append([key, *first, *latest])
        return after

    def capture(self, name, state):
        self.ui.phase(name)
        focus = FOCUS[self.scope][name]
        self.ui.require(self.target(state, focus, name in ('pending', 'settled', 'checking')), 'target')

        def snapshot(*, after_capture=False):
            self.ui.require(self.state() == state, 'content')
            self.frozen()
            return self.ui.paint_geometry()
        self.ui.frame(name, focus, snapshot)
        self.focus_ids.append(state['focused'])

    def activity(self, state, page, due):
        controls = state['controls']
        self.ui.require(state['route'] == 'activity' and state['page'] == page
                        and state['qualified']['card'] is True
                        and (controls['due'] is not None) is due
                        and controls['runs'] and not controls['runs']['disabled']
                        and controls['settings'] and not controls['settings']['disabled']
                        and controls['next']['visible'] is (page == 'first')
                        and controls['previous']['visible'] is (page == 'second'), 'content')
        identity = state['identity'] + [controls['runs']['id'], controls['settings']['id']]
        self.ui.require(all(integer(value) for value in identity), 'content')
        if page == 'second':
            if self.saved is None:
                self.saved = identity
            self.ui.require(identity == self.saved, 'content')

    def reviewed(self, state, progress):
        self.ui.require(state['route'] == 'review' and state['progress'] == progress
                        and state['qualified']['review'] is True and state['controls']['run']
                        and state['controls']['run']['disabled'] is (progress != 'ready'), 'content')

    def forward(self, state, *roles):
        for target in roles:
            control = state['controls'].get(target)
            self.ui.require(control and control['visible'] and not control['disabled'], 'focus-order')
            after = self.send('Tab', state, expect=target)
            self.ui.require(self.target(after, target) and after['focused'] == control['id']
                            and after['identity'] == state['identity'] and after['controls'] == state['controls'],
                            'focus-order')
            state = after
        return state

    def recorded_result(self, before, original):
        self.ui.require(before['checkProgress'] == 'ready' and before['controls']['listing'] is None, 'content')
        state = self.forward(before, 'check')
        self.capture('check-action', state)
        self.ui.phase('local-read')
        action = 'primary' if self.appearance == 'doubled-dark' else 'Return'
        checking = self.send(action, state, expect='check', add=2)
        self.reviewed(checking, original)
        controls = {**state['controls'], 'check': {**state['controls']['check'], 'disabled': True}}
        self.ui.require(checking['checkProgress'] == 'checking' and checking['identity'] == state['identity']
                        and checking['controls'] == controls, 'content')
        self.capture('checking', checking)
        self.ui.phase('read-answer')
        self.ui.owner()
        self.frozen()
        self.ui.require(self.state() == checking and self.ui.read('window.dueVisit.releaseResult()') is True, 'release')
        checked = self.ready(lambda value: value.get('checkProgress') == 'checked', 'content')
        self.reviewed(checked, original)
        listing = checked['controls']['listing']
        entry = checked['controls']['candidateEntry']
        self.ui.require(checked['identity'] == state['identity'] and listing and listing['visible']
                        and entry and entry['visible'] and not entry['disabled'] and state['controls']['candidateEntry'] is None
                        and not listing['disabled'] and checked['controls'] == {
                            **state['controls'], 'listing': listing, 'candidateEntry': entry},
                        'content')
        self.capture('checked', checked)
        state = self.forward(checked, 'listing')
        self.capture('listing', state)
        self.reverse_ids.update({name: state['controls'][name]['id'] for name in ('check', 'listing')})
        return self.candidate_review(state)

    def candidate_review(self, listing):
        entry = self.forward(listing, 'candidateEntry')
        self.ui.require(entry == {**listing, 'focus': 'candidateEntry', 'focused': entry['focused']}
                        and entry['candidatePhase'] == 'none' and len(self.calls) == 8, 'candidate-owner')
        self.capture('candidate-entry', entry)
        self.ui.phase('candidate-open')
        pending = self.send('Return', entry, expect='heading', add=3)
        self.candidate_state(pending, entry, 'pending')
        self.capture('candidate-pending', pending)
        self.ui.phase('candidate-release')
        self.ui.owner()
        self.frozen()
        self.ui.require(self.state() == pending and self.ui.read('window.dueVisit.releaseCandidate()') is True,
                        'release')
        selected = self.ready(lambda value: value.get('candidatePhase') == 'eligible', 'candidate-result')
        self.candidate_state(selected, entry, 'eligible')
        controls = pending['controls']
        self.ui.require(selected['identity'] == pending['identity'] and selected['focused'] == pending['focused']
                        and selected['controls'] == {**controls, 'prepare': selected['controls']['prepare'],
                            'candidateCheck': {**controls['candidateCheck'], 'disabled': False}}, 'candidate-owner')
        self.capture('candidate-selected', selected)
        state = selected
        self.reverse_ids['candidateEntry'] = entry['focused']
        for label, role in (('back', 'candidateBack'), ('check', 'candidateCheck'), ('prepare', 'prepare')):
            state = self.forward(state, role)
            self.ui.require(state == {**selected, 'focus': role, 'focused': state['focused']}, 'candidate-owner')
            self.reverse_ids[role] = state['focused']
            self.capture('candidate-' + label, state)
        for label, role in (('check', 'candidateCheck'), ('back', 'candidateBack')):
            self.ui.phase('candidate-reverse')
            state = self.send('shift+Tab', state, expect=role)
            self.ui.require(state == {**selected, 'focus': role, 'focused': self.reverse_ids[role]}, 'candidate-owner')
            self.capture('candidate-reverse-' + label, state)
        self.ui.phase('candidate-close')
        returned = self.send('Return', state, expect='candidateEntry')
        self.ui.require(returned == entry, 'candidate-owner')
        self.capture('candidate-return', returned)
        self.ui.phase('listing-reverse')
        restored = self.send('shift+Tab', returned, expect='listing')
        self.ui.require(restored == listing, 'candidate-owner')
        self.capture('listing-return', restored)
        return restored

    def candidate_state(self, state, entry, phase):
        controls = state['controls']
        names = {'heading', 'status', 'candidateBack', 'candidateCheck'}
        if phase == 'eligible':
            names.add('prepare')
        identity = state['identity']
        self.ui.require(state['route'] == 'candidates' and state['candidatePhase'] == phase
                        and state['qualified']['candidates'] is True and self.target(state, 'heading')
                        and len(self.calls) == 11 and {k for k, v in controls.items() if v is not None} == names
                        and all(controls[k]['visible'] is True and controls[k]['disabled'] is
                                (k == 'candidateCheck' and phase == 'pending') for k in names), 'candidate-result')
        old = {item['id'] for item in entry['controls'].values() if item} | set(entry['identity'])
        fresh = identity[1:] + [controls[k]['id'] for k in names - {'heading'}]
        self.ui.require(len(identity) == 4 and identity[0] == entry['identity'][0] and identity[2] == state['focused']
                        and all(integer(item) for item in fresh) and len(set(fresh)) == len(fresh)
                        and old.isdisjoint(fresh), 'candidate-owner')

    def review(self, state):
        self.ui.phase('inspect')
        state = self.send('Return', state, expect='heading', add=2)
        self.reviewed(state, 'ready')
        self.capture('review', state)
        state = self.forward(state, 'reviewBack', 'reviewRefs')
        self.capture('terms', state)
        for name, focus in (('authorization', 'authorization'), ('destination', 'destination'),
                            ('request-limits', 'requestLimits')):
            state = self.forward(state, focus)
            self.capture(name, state)
        state = self.forward(state, 'run')
        self.reverse_ids.update({name: state['controls'][name]['id'] for name in
                                 ('run', 'requestLimits', 'destination', 'authorization', 'reviewRefs', 'reviewBack')})
        self.reviewed(state, 'ready')
        self.capture('decision', state)
        self.ui.phase('submit')
        pending = self.send('Return', state, expect='run', add=1)
        self.reviewed(pending, 'pending')
        self.ui.require(pending['identity'] == state['identity'] and pending['focused'] == state['focused'], 'content')
        self.capture('pending', pending)
        self.ui.phase('reply')
        self.ui.owner()
        self.frozen()
        self.ui.require(self.state() == pending and self.ui.read('window.dueVisit.release()') is True, 'release')
        original = 'unconfirmed' if self.appearance == 'doubled-dark' else 'completed'
        settled = self.ready(lambda value: value.get('progress') == original, 'content')
        self.reviewed(settled, original)
        check = settled['controls']['check']
        self.ui.require(pending['controls']['check'] is None and pending['checkProgress'] == 'none'
                        and check and check['visible'] and not check['disabled']
                        and settled['identity'] == pending['identity']
                        and settled['controls'] == {**pending['controls'], 'check': check}, 'content')
        self.capture('settled', settled)
        state = self.recorded_result(settled, original)
        self.ui.phase('return-controls')
        for target in ('check', 'run', 'requestLimits', 'destination', 'authorization', 'reviewRefs', 'reviewBack'):
            state = self.send('shift+Tab', state, expect=target)
        self.capture('back', state)
        self.ui.phase('return-activity')
        state = self.send('Return', state, expect='runs', add=1)
        self.activity(state, 'second', False)
        self.capture('returned', state)
        return state

    def run(self):
        self.ui.phase('today')
        state = self.ready(lambda value: value['route'] == 'today' and value['controls']['activity'], 'route')
        self.ui.require(self.ui.appearance_ready(), 'geometry')
        seen = set()
        while state['focus'] != 'activity':
            self.ui.require(len(seen) < 24 and state['focused'] not in seen and state['route'] == 'today',
                            'focus-order')
            seen.add(state['focused'])
            state = self.send('Tab', state)
        self.ui.phase('open-activity')
        state = self.send('Return', state, expect='heading', add=1)
        self.activity(state, 'first', False)
        state = self.forward(state, 'activityBack', 'refresh', 'next')
        self.capture('first-page', state)
        self.ui.phase('advance')
        first_card = state['identity'][3]
        state = self.send('Return', state, expect='heading', add=1)
        self.activity(state, 'second', self.scope == 'changed')
        self.ui.require(first_card != state['identity'][3], 'content')
        self.capture('second-page', state)
        state = self.forward(state, 'activityBack', 'refresh', 'firstPage', 'previous')
        if self.scope == 'changed':
            state = self.forward(state, 'due')
            self.capture('campaign', state)
            state = self.review(state)
        else:
            state = self.forward(state, 'settings', 'runs')
            self.capture('campaign', state)
        self.ui.phase('records')
        state = self.send('Return', state, expect='heading', add=1)
        outcome = 'current-completed' if self.scope == 'changed' else 'earlier-completed'
        self.ui.require(state['route'] == 'history' and state['qualified']['history'] is True
                        and state['historyOutcome'] == outcome, 'content')
        self.capture('history', state)
        state = self.forward(state, 'historyRefs')
        self.capture('history-owner', state)
        state = self.forward(state, 'historyBack')
        self.capture('history-back', state)
        state = self.forward(state, 'historyUnconfirmed', 'historyAll', 'historyRefresh', 'historyRun')
        self.reverse_ids.update({name: state['controls'][name]['id'] for name in
                                 ('historyBack', 'historyUnconfirmed', 'historyAll', 'historyRefresh', 'historyRun')})
        self.capture('history-run', state)
        self.ui.phase('return-history')
        for target in ('historyRefresh', 'historyAll', 'historyUnconfirmed', 'historyBack'):
            state = self.send('shift+Tab', state, expect=target)
        state = self.send('Return', state, expect='runs', add=1)
        self.activity(state, 'second', False)
        self.capture('resumed', state)
        self.frozen()
        proof = {'calls': self.calls, 'keys': self.gestures, 'focusIds': self.focus_ids}
        self.ui.require(valid_ledger(proof, self.scope, self.appearance), 'ledger')
        return proof


def visit(ui, scope):
    ui.require(type(scope) is str and scope in SCOPES, 'environment')
    return Journey(ui, scope).run()


if __name__ == '__main__':
    if sys.argv[1:] != ['--read-key-release']:
        sys.exit(83)
    try:
        sys.exit(x11_release_code())
    except (OSError, AttributeError, ValueError):
        sys.exit(83)
