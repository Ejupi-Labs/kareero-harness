"""Follow a saved letter back to the same packet by physical keys only."""
import ctypes
import json
import os
import subprocess
import sys
import time

# Each entry fixes the next frame and the entire preceding gesture sequence.
# + is Return, - is reverse Tab, * selects the copy and > changes its role.
PLAN = {
    'goal': ('navToday', 'navSettings', 'goalEntry', '+heading', 'todayBack',
             'browser', 'manual', 'panta', 'agent', 'historyEntry', 'inbox', 'add', 'prepare'),
    'vacancy': ('+heading',),
    'picker': ('adopt',),
    'packet': ('+heading', 'packetBack', 'prepareMaterial', 'copy'),
    'chosen': ('*copy',),
    'first-role': ('cv',),
    'letter-role': ('>cover',),
    'assigned': ('>other',),
    'prepare': ('-copy', '-prepareMaterial'),
    'material': ('+heading',),
    'earlier': ('back', 'language', 'kind', 'fact', 'reviewDraft', 'open'),
    'review': ('+reviewHeading',),
    'version': ('edit',),
    'back': ('-reviewDraft', '-fact', '-kind', '-language', '-back'),
    'baseline': ('+prepareMaterial',),
    'hint': (),
    'locate': ('locate',),
    'returned': ('+original',),
    'guidance': ('-clear', '-other', '-copy', '-stop', '-go'),
    'identity': (),
    'same-file': ('stop', 'copy', 'other', 'clear', 'original'),
}
READING = {'vacancy': 'caption', 'version': 'version', 'hint': 'hint',
           'guidance': 'guidance', 'identity': 'locationIdentity'}
RETURN_PHASES = tuple(name for name, actions in PLAN.items() if actions and actions[0].startswith('-'))
FRAMES = tuple(PLAN)
PHASES = ('today', *FRAMES)
SCOPES = {'original': FRAMES[:FRAMES.index('hint')],
          'changed': tuple(name for name in FRAMES if name not in ('back', 'baseline'))}
KEYS = ('Tab', 'Return', 'shift+Tab', 'Up', 'Down', 'space')
ACTIVATIONS = {
    'goalEntry': ('goal', 9), 'prepare': ('picker', 10), 'adopt': ('packet', 13),
    'copy': ('chosen', 13), 'cv': ('letterRole', 13), 'cover': ('assigned', 13),
    'prepareMaterial': ('material', 17), 'open': ('review', 18),
    'back': ('returned', 20), 'locate': ('returned', 20),
}
ROUTE = {'today': 'today', 'goal': 'goal', 'picker': 'picker', 'packet': 'packet',
         'chosen': 'packet', 'letterRole': 'packet', 'assigned': 'packet',
         'material': 'material', 'review': 'material', 'returned': 'packet'}
PACKET = ('packetBack', 'prepareMaterial', 'copy', 'original', 'start', 'refreshPacket')
MATERIAL = ('back', 'language', 'kind', 'fact', 'reviewDraft', 'open', 'refresh')
ASSIGNED = (*PACKET, 'cv', 'cover', 'other', 'clear')
CONTROLS = {
    'today': ('navToday', 'navSettings', 'goalEntry'),
    'goal': ('todayBack', 'browser', 'manual', 'panta', 'agent', 'historyEntry', 'inbox', 'add', 'prepare'),
    'picker': ('adopt', 'check', 'candidatesBack'),
    'packet': PACKET, 'chosen': (*PACKET, 'cv', 'cover', 'other'),
    'letterRole': ASSIGNED, 'assigned': ASSIGNED, 'returned': ASSIGNED,
    'material': MATERIAL, 'review': (*MATERIAL, 'reviewHeading', 'edit'),
}


def control_names(scope, phase):
    names = {'heading', *CONTROLS[phase]}
    if scope == 'changed':
        names.update({'returned': ('go', 'stop'), 'review': ('locate',)}.get(phase, ()))
    return names


def disabled(phase, name):
    return name == 'reviewDraft' or name == 'start' and phase in ('packet', 'chosen')


def movement(action):
    return {'+': 'Return', '-': 'shift+Tab', '*': 'space', '>': 'Down'}.get(action[0], 'Tab'), action.lstrip('+-*>')


FOCUS, STATE = {}, {}
for subject, frames in SCOPES.items():
    FOCUS[subject] = {}
    role, stage = 'body', 'today'
    for frame in frames:
        for action in PLAN[frame]:
            if action[0] in '+*>':
                stage = ACTIVATIONS[role][0]
            role = movement(action)[1]
        FOCUS[subject][frame] = role
        STATE[frame] = stage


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
    ordinary = [[command, None] for command in (
        'list_goal_campaign_shortlist', 'get_goal_browser_listings', 'list_goal_manual_listings',
        'list_goal_vacancies', 'plugin:event|listen', 'get_goal_search', 'return_to_goal_search')]
    return [['get_today', None], ['open_saved_goal_entry', None], *ordinary,
            ['manage_goal_packet_candidate', 'get'], ['manage_goal_packet_candidate', 'adopt'],
            *[[name, None] for name in (
                'list_career_documents', 'list_campaign_document_packets', 'list_profile_facts',
                'list_career_documents', 'list_campaign_materials', 'read_campaign_cv_draft',
                'read_campaign_standalone_letter', 'list_career_documents', 'list_campaign_document_packets')]]


def position(pair):
    return (type(pair) is list and len(pair) == 2 and integer(pair[0], 0, 0)
            and integer(pair[1], 0, 6_400_000))


def owns(ids, label, value):
    if not integer(value):
        return False
    if label not in ids and value not in ids.values():
        ids[label] = value
    return ids.get(label) == value


def valid_ledger(proof, scope, appearance):
    if (type(scope) is not str or scope not in SCOPES or type(appearance) is not str or appearance not in FONTS
            or type(proof) is not dict or set(proof) != {'keys', 'calls', 'focusIds', 'positions', 'offsets'}
            or proof['calls'] != expected_calls(scope) or type(proof['keys']) is not list
            or not integer(len(proof['keys']), 1, 70)
            or any(type(proof[field]) is not list or len(proof[field]) != len(SCOPES[scope])
                   for field in ('focusIds', 'positions', 'offsets'))):
        return False
    owner, identity, phase = 'body', None, 'today'
    index = 0
    ids = {}
    scroll = [0, 0]
    for i, frame in enumerate(SCOPES[scope]):
        end = proof['offsets'][i]
        actions = PLAN[frame]
        if (not integer(end, index + len(actions), len(proof['keys']))
                or frame not in READING and end != index + len(actions)):
            return False
        direction = None
        for j in range(end - index):
            row = proof['keys'][index]
            if type(row) is not list or len(row) != 7:
                return False
            key, before, previous, after, current, start, finish = row
            if (not position(start) or not position(finish) or start != scroll or before != owner
                    or not integer(previous) or identity is not None and previous != identity):
                return False
            if index == 0:
                ids['body'] = previous
            if j < len(actions):
                if (key, after) != movement(actions[j]):
                    return False
                if actions[j][0] in '+*>':
                    phase, _ = ACTIVATIONS[owner]
            else:
                if (key not in ('Up', 'Down') or direction not in (None, key) or after != before
                        or current != previous or (finish[1] - start[1]) * (1 if key == 'Down' else -1) <= 0):
                    return False
                direction = key
            role = phase + '.' + after
            if not owns(ids, role, current):
                return False
            owner, identity, scroll = after, current, finish
            index += 1
        if (owner != FOCUS[scope][frame] or not integer(proof['focusIds'][i])
                or proof['focusIds'][i] != identity or not position(proof['positions'][i])
                or proof['positions'][i] != scroll):
            return False
    return index == len(proof['keys'])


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


def check_edges(edges, key, before, after, *, start, end, radio=None):
    """Check the product events, independently of the required live release sample."""
    if key == 'shift+Tab':
        return reverse_issue(edges, before, after, start=start, end=end) is None
    if type(edges) is not list or not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000):
        return False
    if key in ('Up', 'Down') and before == after:
        names, code, number = (key.lower(),), 'Arrow' + key, 38 if key == 'Up' else 40
        order = [(kind, names, code, number, False, before) for kind in ('keydown', 'keyup')]
    elif key == 'space' and before[0] == after[0] == 'copy':
        order = [(kind, ('space',), 'Space', 32, False, before) for kind in ('keydown', 'keyup')]
    elif key == 'Down' and (before[0], after[0]) in (('cv', 'cover'), ('cover', 'other')):
        if not integer(radio) or radio in (before[1], after[1]):
            return False
        order = [('keydown', ('down',), 'ArrowDown', 40, False, before),
                 ('keyup', ('down',), 'ArrowDown', 40, False, after)]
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
    if key in ('Return', 'space') or key == 'Down' and before != after:
        if key == 'Down' and not clicks:
            return True
        target = (after[0], radio) if key == 'Down' else before
        if (len(clicks) != 1 or not integer(clicks[0].get('identity'))
                or not integer(clicks[0].get('detail'), 0, 0) or clicks[0].get('shift') is not False
                or (clicks[0].get('owner'), clicks[0].get('identity')) != target
                or edges[2 if key == 'space' else 1] is not clicks[0]):
            return False
    elif clicks:
        return False
    return True


CONTENT_FRAMES = FRAMES
CONTENT_PHASES = {
    'content-phase': CONTENT_FRAMES, 'content-owner': CONTENT_FRAMES,
    'content-identity': CONTENT_FRAMES, 'content-status': CONTENT_FRAMES,
    'content-files': CONTENT_FRAMES, 'content-capture': CONTENT_FRAMES,
}


def content_reason(frame, state, phase):
    if frame not in CONTENT_FRAMES:
        return 'content'
    issue = state.get('issue')
    if state.get('phase') != phase or state.get('route') != ROUTE[phase] or issue == 'phase':
        return 'content-phase'
    if issue == 'identity':
        return 'content-identity'
    if issue == 'status':
        return 'content-status'
    if issue == 'files':
        return 'content-files'
    return 'content-owner'


def matches(state, scope, phase, focus, owners):
    route = ROUTE[phase]
    names = control_names(scope, phase)
    controls = state.get('controls')
    identity = state.get('identity')
    if (state.get('qualified') is not True or state.get('issue') is not None
            or state.get('phase') != phase or state.get('route') != route
            or state.get('focus') != focus or not integer(state.get('focused')) or not position(state.get('scroll'))
            or type(identity) is not list or len(identity) != 3 or not all(integer(value) for value in identity)
            or type(controls) is not dict or set(controls) != names):
        return False
    label = phase
    if not owns(owners, 'main', identity[0]) or not owns(owners, label + '.root', identity[1]):
        return False
    for name, info in controls.items():
        if (type(info) is not dict or info.get('visible') is not True or info.get('disabled') is not disabled(phase, name)
                or not owns(owners, label + '.' + name, info.get('id'))):
            return False
    if identity[2] != controls['heading']['id']:
        return False
    if focus == 'body':
        return phase == 'today' and state['scroll'] == [0, 0] and owns(owners, focus, state['focused'])
    return focus in controls and controls[focus]['id'] == state['focused']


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

    def state(self, reason='document'):
        value = self.ui.read('window.packetVisit?.inspect()')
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

        value = self.ui.read(f'window.packetVisit.trace({self.offset})')
        self.ui.require(type(value) is dict and type(value.get('events')) is list
                        and integer(value.get('count'), self.offset, 250)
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

    def send(self, key, before, expect, phase, count):
        self.ui.require(integer(before['focused']) and len(self.gestures) < 70, 'target')
        start = None
        reverse = key == 'shift+Tab'
        first = (before['focus'], before['focused'])
        change = key in ('Return', 'space') or key == 'Down' and expect != first[0]
        if change:
            self.ui.require(self.target(before, first[0]), 'target')
        if reverse:
            destination = before['controls'][expect]
            self.ui.require(self.target(before, first[0], disabled(phase, first[0])) and destination['visible'] is True
                            and destination['disabled'] is disabled(phase, expect) and integer(destination['id']), 'reverse-owner')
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

        preflight()
        self.ui.key(key, preflight, reverse_edge if reverse else None)
        after = self.state()
        self.ui.require(matches(after, self.scope, phase, expect, self.owners),
                        content_reason(self.ui.step, after, phase))
        if not change:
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
            if key == 'Down' and change:
                bounds['radio'] = before['controls'][expect]['id']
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

    def reading(self, state, name):
        direction = None
        while True:
            self.ui.owner()
            self.frozen()
            data = self.ui.paint_geometry()[1]
            row = data[READING[name]]
            self.ui.require(row and data['scroll'][-2:] == state['scroll'] and self.state() == state, 'geometry')
            _, top, _, bottom = row['box']
            height = data['viewport'][3]
            if 0 <= top and bottom <= height:
                return state
            key = 'Up' if top < 0 else 'Down'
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
            self.ui.require(self.state() == state, 'content-capture' if name in CONTENT_FRAMES else 'content')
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
        phase, count = 'today', 1
        self.ui.require(matches(state, self.scope, phase, 'body', self.owners), 'route')
        self.frozen()
        for name in SCOPES[self.scope]:
            self.ui.phase(name)
            for action in PLAN[name]:
                key, role = movement(action)
                if action[0] in '+*>':
                    phase, count = ACTIVATIONS[state['focus']]
                else:
                    self.ui.require(role in state['controls'], 'focus-order')
                state = self.send(key, state, role, phase, count)
            if name in READING:
                state = self.reading(state, name)
            self.capture(name, state)
        self.frozen()
        proof = {'calls': self.calls, 'keys': self.gestures, 'focusIds': self.focus_ids,
                 'positions': self.positions, 'offsets': self.offsets}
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
