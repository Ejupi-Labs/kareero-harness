"""Follow the two ports through Settings with native input and one bounded check."""
import ctypes
import os
import subprocess
import sys
import time

CONTROLS = ('settings', 'heading', 'connections', 'back', 'setup', 'port', 'find', 'cancel',
            'first', 'check', 'firstDisconnect', 'secondDisconnect', 'instructions', 'start', 'stop')
ACTIVE = ('original', 'matched')
TRIAL = ('matched', 'departure')
SOURCES = (*ACTIVE, 'departure', 'absent', 'foreign', 'unsupported')
PRODUCTS = ('before', 'current')
FONTS = {'light': 16, 'doubled-dark': 32}
MAX_INPUT = 78
MAX_READING_KEYS = 12
NAVIGATION = ('Tab','shift+Tab','Up')
KEYBOARD_EDGES = {'Up': ('up','ArrowUp',38), 'Tab': ('tab', 'Tab', 9), 'Return': ('return', 'Enter', 13)}
KEYS = (*KEYBOARD_EDGES, 'shift+Tab')
COMMON = {'today':'settings', 'settings':'connections', 'first-row':'firstDisconnect',
          'second-row':'secondDisconnect', 'setup':'setup', 'editor':'port', 'discovery':'find',
          'cancel':'cancel', 'restored':'setup'}
HEADERS = {'second-header':'secondHeader','first-header':'firstHeader'}
CONTEXT = {'first': ('firstHeader','firstEndpoint','firstNotice'),
           'check': ('secondHeader','secondEndpoint','description')}
CHECK = {'second-header':'check', 'first-header':'first', 'action':'check', 'pending':'check', 'answer':'check'}
REOPEN = {'reopened':'heading', 'final-back':'back', 'finished-back':'connections'}
START = {'instructions':'instructions', 'start':'start', 'checking':'start'}
STOP = {'stop':'stop', 'stopping':'stop', 'cancelled':'stop'}
RETIRE = {'retiring':'start', 'polling':'start', 'retired':'start'}
FRAME_FOCUS = {**COMMON, **CHECK, **START, **STOP, 'back':'back', 'returned':'connections',
               'reopened':'heading', **RETIRE, **REOPEN}
FRAMES = tuple(FRAME_FOCUS)
PHASES = ('opening', 'choose', 'release', 'notice', 'release-stop', 'release-status', 'release-start', *FRAMES)
READS = ['read_provider_connection_action', 'get_provider_catalog_state', 'list_provider_connections']
COMMAND = 'check_saved_local_model'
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
RETURN_REASONS = ('first-preflight', 'first-drift', 'first-replaced', 'first-wrong', 'first-late',
                  'first-transient', 'first-proof', 'later-preflight', 'later-drift', 'later-owner') + tuple(
    f'first-still-{mouse}-{tab}-{motion}' for mouse in ('prevented', 'native')
    for tab in ('cancelled', 'open') for motion in ('moved', 'fixed'))
DISPLAY = ':86'
XAUTHORITY = '/visit/home/display.auth'
X11_LIBRARY = '/usr/lib/x86_64-linux-gnu/libX11.so.6'


def integer(value, low=1, high=4096):
    return type(value) is int and low <= value <= high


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


EVENT_FIELDS = {'kind', 'trusted', 'owner', 'identity', 'key', 'code', 'keyCode', 'shift', 'control',
                'alt', 'meta', 'altGraph', 'focused', 'observedAt', 'repeat', 'composing', 'detail'}
MOUSE_FIELDS = {'controlFocus', 'button', 'buttons', 'clientX', 'clientY'}


def allowed(product, source, appearance):
    return (appearance in FONTS and source in SOURCES and product in PRODUCTS
            and (product == 'before') == (source == 'original')
            and (source in (*ACTIVE, 'departure') or appearance == 'light'))


def frame_names(product, source):
    if source == 'departure':
        return ('today', 'settings', *START, 'back', 'returned', 'reopened', *RETIRE, 'final-back', 'finished-back')
    checks = tuple(CHECK) if source in ACTIVE else ()
    trial = (*START, *STOP) if source == 'matched' else ()
    reopen = tuple(REOPEN) if source in ACTIVE else ()
    return (*COMMON, *checks, *trial, 'back', 'returned', *reopen)


def pointer_count(product, source, appearance):
    return int(allowed(product, source, appearance) and source in ACTIVE and appearance == 'doubled-dark')


def commands(source):
    plan = ['get_today', *READS]
    if source in ACTIVE:
        plan.append(COMMAND)
    if source in TRIAL:
        plan.extend(['start', 'stop'])
    if source in (*ACTIVE, 'departure'):
        plan.extend(READS)
    if source == 'departure':
        plan.append('status')
    return plan


def valid_calls(calls, product, source, *, complete):
    expected = commands(source)
    return (type(calls) is list and bool(calls) and allowed(product, source, 'light')
            and calls == (expected if complete else expected[:len(calls)]))


def valid_owner(owner):
    return (type(owner) is list and len(owner) == 2 and owner[0] in (*CONTROLS, 'other')
            and integer(owner[1]))


def exact_events(edges, start, end):
    if type(edges) is not list or not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000):
        return False
    for edge in edges:
        if type(edge) is not dict or edge.get('kind') not in ('keydown', 'keyup', 'mousedown', 'mouseup', 'click'):
            return False
        mouse = not edge['kind'].startswith('key')
        if (edge.keys() != (EVENT_FIELDS | MOUSE_FIELDS if mouse else EVENT_FIELDS)
                or edge['trusted'] is not True or edge['focused'] is not True
                or type(edge['shift']) is not bool or not integer(edge['observedAt'], start, end)
                or any(edge[flag] is not False for flag, _ in REVERSE_FLAGS)
                or not valid_owner([edge['owner'], edge['identity']])):
            return False
        if not mouse and not integer(edge['detail'], 0, 0):
            return False
        if mouse and (edge['key'] is not None or edge['code'] != '' or edge['keyCode'] is not None
                      or type(edge['controlFocus']) is not bool
                      or not integer(edge['button'], 0, 0) or not integer(edge['buttons'], 0, 1)
                      or not integer(edge['detail'], 0, 1) or not integer(edge['clientX'], 0, 959)
                      or not integer(edge['clientY'], 0, 699)):
            return False
        start = edge['observedAt']
    return True


def valid_edges(events, key, before, after, *, start, end, point=None, native=False, through=None):
    if not valid_owner(before) or not valid_owner(after) or not exact_events(events, start, end):
        return False
    if through is not None and (not key.startswith('shift+') or not integer(through, 1, 4)):
        return False
    def owned(edge, owner):
        return [edge['owner'], edge['identity']] == owner
    if key == 'primary':
        if (type(point) is not list or len(point) != 2 or not integer(point[0], 0, 599)
                or not integer(point[1], 0, 479) or before != after or before[0] != 'check'
                or native or len(events) != 3):
            return False
        return all(edge['kind'] == kind and edge['buttons'] == buttons and edge['detail'] == 1
                   and edge['controlFocus'] is True and not edge['shift'] and owned(edge, before)
                   and [edge['clientX'], edge['clientY']] == point
                   for edge, kind, buttons in zip(events, ('mousedown', 'mouseup', 'click'), (1, 0, 0), strict=True))
    if point is not None:
        return False
    if key == 'shift+Tab':
        if through is None and native is not True:
            return False
        return reverse_issue(events, tuple(before), tuple(after), start=start, end=end,
                             through=through if through is not None else 4) is None
    if key == 'Up' and (before != after or before[0] not in ('first','check','instructions')):
        return False
    if key not in KEYBOARD_EDGES or native:
        return False
    logical, code, number = KEYBOARD_EDGES[key]
    keys = [edge for edge in events if edge['kind'] != 'click']
    clicks = [edge for edge in events if edge['kind'] == 'click']
    expected = [('keydown', logical, code, number, False, before),
                ('keyup', logical, code, number, False, after)]
    if len(keys) != len(expected):
        return False
    for edge, (kind, name, physical, digit, shift, owner) in zip(keys, expected, strict=True):
        if (edge['kind'], edge['key'], edge['code'], edge['keyCode']) != (kind, name, physical, digit):
            return False
        if edge['shift'] is not shift:
            return False
        # A keyboard activation can destroy its trigger before release. It may
        # release to the pre-action owner or the exact live successor observed.
        if not owned(edge, owner) and not (key == 'Return' and kind == 'keyup' and owned(edge, before)):
            return False
    if key != 'Return':
        return not clicks
    return (len(clicks) == 1 and len(events) == 3 and owned(clicks[0], before)
            and clicks[0]['controlFocus'] and clicks[0]['buttons'] == 0 and clicks[0]['detail'] == 0 and not clicks[0]['shift']
            and events[1] is clicks[0])


def expected_actions(product, source, appearance):
    if source == 'departure':
        return [('Return', key) for key in ('settings','connections','start','back','connections','back')]
    actions = [('Return', key) for key in ('settings', 'connections', 'setup', 'cancel')]
    if source in ACTIVE:
        actions.append(('primary' if pointer_count(product, source, appearance) else 'Return', 'check'))
        if source == 'matched':
            actions.extend([('Return','start'), ('Return','stop')])
        actions.extend([('Return','back'), ('Return','connections')])
    return actions + [('Return','back')]


def valid_bounds(box):
    return (type(box) is list and len(box) == 4 and all(integer(x, -6400000, 6400000) for x in box)
            and box[0] < box[2] and box[1] < box[3])


def reading_motion(before, after):
    delta = after[1] - before[1]
    return (0 < delta <= 96*64 and after[3] - before[3] == delta and before[::2] == after[::2])


def forward_owner(step, controls):
    disconnect, check = controls['firstDisconnect'], controls['check']
    return bool(step and step['key'] == 'Tab' and disconnect and not disconnect['disabled']
                and not disconnect['held'] and check and step['before'] == ['firstDisconnect', disconnect['id']]
                and step['after'] == ['check', check['id']])


def valid_return(proof, path):
    return (type(proof) is dict and proof.keys() == {'mouse', 'tab', 'path', 'moved'}
            and type(proof['mouse']) is bool and type(proof['moved']) is bool
            and type(proof['tab']) is bool and proof['path'] == path)


def valid_gestures(rows, product, source, appearance, *, complete=True):
    if type(rows) is not list or not int(complete) <= len(rows) <= MAX_INPUT:
        return False
    actions, previous, previous_key, observed_end = [], None, None, 0
    reading = {'first':0,'check':0,'instructions':0}
    for row in rows:
        fields = {'key', 'before', 'after', 'start', 'end', 'point', 'native', 'events', 'fromBox', 'toBox'}
        if previous_key == 'primary':
            fields.add('returnProof')
        if (type(row) is not dict or row.keys() != fields
                or not valid_bounds(row['fromBox']) or not valid_bounds(row['toBox'])
                or type(row['key']) is not str or type(row['native']) is not bool
                or not integer(row['start'], observed_end, 120_000_000)
                or previous is not None and row['before'] != previous
                or not valid_edges(row['events'], row['key'], row['before'], row['after'],
                                   start=row['start'], end=row['end'], point=row['point'], native=row['native'])):
            return False
        if previous_key == 'primary' and (row['key'] != 'shift+Tab' or row['after'][0] != 'firstDisconnect'
                                          or not valid_return(row['returnProof'], 'direct')):
            return False
        observed_end, previous, previous_key = row['end'], row['after'], row['key']
        if row['key'] == 'primary':
            left, top, right, bottom = row['fromBox']
            if row['point'] != [(left + right) // 128, (top + bottom) // 128]:
                return False
        if row['key'] == 'Up':
            owner = row['before'][0]
            reading[owner] += 1
            permitted = (source in TRIAL and appearance == 'doubled-dark' and
                         len(actions) == (2 if source == 'departure' else 5)) if owner == 'instructions' else (
                         pointer_count(product,source,appearance) and len(actions) == 4)
            if (not permitted
                    or reading[owner] > MAX_READING_KEYS or owner == 'check' and reading['first']
                    or not reading_motion(row['fromBox'],row['toBox'])):
                return False
        elif row['key'] in ('Tab', 'shift+Tab'):
            if row['before'] == row['after'] or actions == expected_actions(product, source, appearance):
                return False
        else:
            if row['key'] != 'Return' and (row['after'][0] != row['before'][0] or
                    row['after'] != row['before']):
                return False
            if row['before'][0] in ('check','start','stop') and row['after'] != row['before']:
                return False
            actions.append((row['key'], row['before'][0]))
    expected = expected_actions(product, source, appearance)
    return (actions == expected and previous_key == 'Return' and previous[0] == 'connections'
            if complete else actions == expected[:len(actions)])


def calls_match_inputs(calls, gestures):
    # A connection read can still be settling when Return is released.
    limit = 1
    for step in gestures:
        if (limit == 9 and calls[4:6] == ['start','stop'] and step['key'] == 'Tab'
                and step['after'][0] == 'start'):
            limit += 1
        if step['key'] in NAVIGATION:
            continue
        control = step['before'][0]
        if control == 'connections':
            limit += len(READS)
        elif control in ('check','start','stop'):
            limit += 1
        elif control == 'back' and calls[4:5] == ['start'] and limit == 5:
            limit += 1
    return len(calls) <= limit


def shifted_state(before, fresh, key, position):
    if key == 'shift+Tab' and position >= 2 and before.get('trial') == 'cancelled' and before['focus'] == 'stop':
        controls = before['controls']
        if not (controls['stop']['held'] and fresh['focus'] == 'start' and fresh['focused'] == controls['start']['id']):
            return False
        before = {**before, 'controls':{**controls, 'stop':None}}
    return key == 'shift+Tab' and all(before[k] == fresh[k] for k in before if k not in ('focus','focused','bounds'))


class Journey:
    def __init__(self, ui, product, source):
        self.ui, self.product, self.source = ui, product, source
        self.appearance = ui.appearance
        self.offset = 0
        self.gestures = []
        self.calls = []
        self.main = None
        self.returning = None

    def state(self, *, staged=False):
        return self.checked_state(self.ui.read('window.modelVisit?.inspect()'), staged=staged)

    def checked_state(self, value, *, staged):
        self.ui.require(type(value) is dict and value.get('document') is True and value.get('failed') is False,
                        'document')
        self.returning = value.pop('returning', None)
        calls = value.get('calls')
        self.ui.require(valid_calls(calls, self.product, self.source, complete=False)
                        and calls[:len(self.calls)] == self.calls, 'call')
        self.ui.require(integer(value.get('main')) and (self.main is None or value['main'] == self.main), 'route')
        self.ui.require(valid_bounds(value.get('bounds')), 'geometry')
        self.ui.require(valid_owner(self.owner(value)), 'event-owner')
        if not staged:
            self.ui.require(calls_match_inputs(calls, self.gestures), 'call')
            self.calls = calls
        self.main = value['main']
        return value

    def ready(self, predicate, reason='content'):
        def read():
            state = self.state()
            return state if predicate(state) else None
        return self.ui.until(read, reason, 5)

    def trace(self):
        return self.checked_trace(self.ui.read(f'window.modelVisit.trace({self.offset})'))

    def checked_trace(self, result):
        self.ui.require(type(result) is dict and result.keys() == {'events','count','observedAt','failed'}
                        and result['failed'] is False and type(result['events']) is list
                        and integer(result['count'],0,360)
                        and result.get('count') == self.offset + len(result['events'])
                        and integer(result.get('observedAt'), 0, 120_000_000), 'trace')
        return result

    def departure_pair(self, *, released):
        state = 'window.modelVisit?.inspect()'
        trace = f'window.modelVisit.trace({self.offset})'
        expressions = (trace, state) if released else (state, trace)
        # read checks the native owner at entry. Retain the second check
        # immediately after this one synchronous observation.
        pair = self.ui.read('[' + ', '.join(expressions) + ']')
        self.ui.owner()
        self.ui.require(type(pair) is list and len(pair) == 2, 'trace')
        sample, events = reversed(pair) if released else pair
        self.ui.require(type(sample) is dict and sample.keys() == {
            *FIELDS, 'document', 'failed', 'calls', 'focus', 'bounds', 'controls'}, 'document')
        return sample, events

    @staticmethod
    def owner(state):
        return [state.get('focus'), state.get('focused')]

    @staticmethod
    def focuses(state, name):
        target = state['controls'].get(name)
        return bool(target and not target['disabled'] and [name, target['id']] == Journey.owner(state))

    def return_from_check(self, action, held, answer):
        # Use the first step of the existing traversal, never a corrective key.
        target = action['controls']['firstDisconnect']
        self.ui.require(target and integer(target['id']) and not target['disabled'] and not target['held']
                        and len(self.gestures) >= 2 and self.gestures[-1]['key'] == 'primary'
                        and forward_owner(self.gestures[-2], action['controls'])
                        and all(state['controls']['firstDisconnect'] == target and self.focuses(state, 'check')
                                and self.owner(state) == self.gestures[-1]['after']
                                for state in (action, held, answer)), 'target')
        self.send('shift+Tab', answer, allow=('firstDisconnect',))

    def commit(self, row, count, calls):
        # A failed gesture, including calls made during it, cannot become evidence.
        candidate = [*self.gestures, row]
        self.ui.require(valid_gestures(candidate, self.product, self.source, self.appearance, complete=False),
                        'continuity')
        self.ui.require(integer(count,0,360) and count == sum(len(step['events']) for step in candidate),'trace')
        self.ui.require(valid_calls(calls,self.product,self.source,complete=False)
                        and calls[:len(self.calls)] == self.calls and calls_match_inputs(calls,candidate), 'call')
        self.gestures, self.offset, self.calls = candidate, count, calls

    def send(self, key, before, allow=None):
        self.ui.require(len(self.gestures) < MAX_INPUT and valid_owner(self.owner(before)), 'input')
        initial = self.owner(before)
        first = bool(self.gestures and self.gestures[-1]['key'] == 'primary')
        later = not first and self.ui.step == 'back' and key == 'shift+Tab'
        self.ui.require(not self.gestures or initial == self.gestures[-1]['after'],'continuity')
        if key == 'Up':
            notice = (self.source in TRIAL and self.ui.step == 'notice' and self.appearance == 'doubled-dark'
                      and self.focuses(before,'instructions') and before['trial'] == 'ready'
                      and before['calls'] == self.plan_before_trial())
            self.ui.require(notice or pointer_count(self.product,self.source,self.appearance) and self.ui.step == 'choose'
                            and initial[0] in ('first','check') and self.focuses(before,initial[0]) and before['proof']
                            and before['calls'] == ['get_today',*READS] and not before['pending'], 'target')
        if key not in NAVIGATION:
            index = sum(row['key'] not in NAVIGATION for row in self.gestures)
            actions = expected_actions(self.product, self.source, self.appearance)
            self.ui.require(index < len(actions) and actions[index] == (key, initial[0])
                            and self.focuses(before, initial[0])
                            and not before['controls'][initial[0]]['held'], 'target')
        start = None
        last_prefix = []
        release_proved = False
        settled = None
        pair = (later and self.product == 'current' and self.source == 'departure'
                and before.get('trial') == 'checking' and before['calls'] == [*self.plan_before_trial(), 'start'])
        last_sample = 0

        def paired_trace(events):
            nonlocal last_sample
            trace = self.checked_trace(events)
            self.ui.require(trace['observedAt'] >= last_sample, 'trace')
            last_sample = trace['observedAt']
            return trace

        def boundary():
            if not pair:
                return self.state(staged=True), self.trace
            sample, events = self.departure_pair(released=False)
            state = self.checked_state(sample, staged=True)
            self.ui.require(state.keys() == before.keys(), 'document')
            return state, lambda: paired_trace(events)

        def preflight():
            nonlocal start
            state, read_trace = boundary()
            self.ui.require(state == before,
                            'first-preflight' if first else 'later-preflight' if later else 'event-owner')
            if first:
                self.ui.require(self.returning and self.returning.get('path') == 'held', 'first-transient')
            trace = read_trace()
            self.ui.require(not trace['events'], 'trace')
            start = trace['observedAt']
            return True

        def edge(position):
            nonlocal settled, release_proved, last_prefix
            fresh, read_trace = boundary()
            self.ui.require(fresh['calls'] == before['calls'], 'call')
            if first:
                self.ui.require(all(fresh['controls'][k] == before['controls'][k]
                                    for k in ('check','firstDisconnect')), 'first-replaced')
            self.ui.require(shifted_state(before, fresh, key, position),
                            'first-drift' if first else 'later-drift' if later else 'event-owner')
            trace = read_trace()
            result = trace['events']
            self.ui.require(result[:len(last_prefix)] == last_prefix and len(result) == position,
                            'trace')
            after = self.owner(fresh)
            if position == 2:
                settled = after
            expected = initial if position == 1 else settled
            self.ui.require(key == 'shift+Tab' and after == expected,
                            'first-late' if first else 'later-owner' if later else 'event-owner')
            reason = reverse_issue(result, tuple(initial), tuple(after), start=start,
                                   end=trace['observedAt'], through=position)
            self.ui.require(exact_events(result, start, trace['observedAt']) and reason is None,
                            reason or 'edge')
            if position == 4:
                self.ui.owner()
                native = native_release(self.ui.deadline)
                self.ui.owner()
                issue = native if native in ('mask','keys') else 'unavailable'
                self.ui.require(native == 'released', f'reverse-release-{issue}-4')
                if pair:
                    sample, events = self.departure_pair(released=True)
                    repeated = paired_trace(events)
                    self.ui.require(repeated['events'] == result
                                    and exact_events(repeated['events'], start, repeated['observedAt'])
                                    and self.checked_state(sample, staged=True) == fresh, 'reverse-release-trace-4')
                else:
                    repeated = self.trace()
                    self.ui.require(repeated['events'] == result and self.state(staged=True) == fresh, 'reverse-release-trace-4')
                release_proved = True
            last_prefix = result

        point = self.ui.primary_check(preflight) if key == 'primary' else None
        if key != 'primary':
            self.ui.key(key, preflight, edge)
        after, read_trace = boundary()
        if pair:
            self.ui.require(shifted_state(before, after, key, 4) and self.owner(after) == settled, 'later-drift')
        if key == 'Up':
            self.ui.require(after == {**before,'bounds':after['bounds']},'target')
        if first:
            self.ui.require(self.owner(after) == settled, 'first-late')
            self.ui.require(all(after['controls'][k] == before['controls'][k]
                                for k in ('check','firstDisconnect')), 'first-replaced')
            self.ui.require(shifted_state(before, after, key, 4), 'first-drift')
            proof = self.returning
            if settled == initial and valid_return(proof, 'held'):
                mouse = 'prevented' if proof['mouse'] else 'native'
                tab = 'cancelled' if proof['tab'] else 'open'
                motion = 'moved' if proof['moved'] else 'fixed'
                self.ui.require(False, f'first-still-{mouse}-{tab}-{motion}')
            self.ui.require(settled == initial or self.focuses(after, 'firstDisconnect'), 'first-wrong')
            self.ui.require(proof and proof.get('path') != 'transient', 'first-transient')
            self.ui.require(valid_return(proof, 'direct'), 'first-proof')
        self.ui.require(allow is None or after['focus'] in allow, 'event-owner')
        trace = read_trace()
        self.ui.require(trace['events'][:len(last_prefix)] == last_prefix, 'trace')
        self.ui.require(valid_edges(trace['events'], key, initial, self.owner(after), start=start,
                                        end=trace['observedAt'], point=point, native=release_proved), 'edge')
        if key == 'Return' and (initial[0] in ('start','stop') or
                initial[0] == 'back' and self.source == 'departure' and before['trial'] == 'checking'):
            expected = 'start' if initial[0] == 'start' else 'stop'
            self.ui.require(after['calls'] == [*before['calls'],expected] and not after['pending'], 'call')
        elif initial[0] not in ('connections', 'check') or key not in ('Return', 'primary'):
            self.ui.require(after['calls'] == before['calls'] and after['pending'] == before['pending'],
                            'call')
        if first:
            self.ui.require(key == 'shift+Tab' and self.focuses(after, 'firstDisconnect')
                            and after['controls']['firstDisconnect'] == before['controls']['firstDisconnect'], 'first-replaced')
        self.commit({'key': key, 'before': initial, 'after': self.owner(after), 'start': start,
                              'end': trace['observedAt'], 'point': point, 'native': release_proved,
                              'events': trace['events'], 'fromBox': before['bounds'], 'toBox': after['bounds'],
                              **({'returnProof': proof} if first else {})},
                    trace['count'], after['calls'])
        return after

    def plan_before_trial(self):
        return ['get_today', *READS] + ([COMMAND] if self.source == 'matched' else [])

    def focus(self, name, *, reverse=False, held=False):
        first = self.ready(lambda s: s['controls'].get(name))
        target = first['controls'][name]
        self.ui.require(not target['disabled'] and target['held'] is held, 'target')
        seen = set()
        state = first
        for _ in range(30):
            self.ui.require(state['controls'].get(name) == target, 'target')
            if self.focuses(state, name):
                return state
            self.ui.require(state['focused'] not in seen, 'focus-order')
            seen.add(state['focused'])
            state = self.send('shift+Tab' if reverse else 'Tab', state)
        self.ui.require(False, 'focus-order')

    def fire(self, name, *, frame=None, allow=None):
        state = self.focus(name)
        if frame:
            state = self.frame(frame, state)
        return self.activate(state, allow=allow)

    def activate(self, state, *, allow=None, key='Return'):
        geometry = self.ui.measure_now(state['focus'])
        self.ui.require(geometry, 'target')
        return self.send(key, state, allow=allow)

    def frame(self, name, state):
        initial = self.owner(state)
        self.ui.require(initial[0] == FRAME_FOCUS[name] and self.focuses(state, initial[0]), 'target')
        self.ui.phase(name)
        trace = self.trace()
        self.ui.require(not trace['events'], 'trace')

        def measure(*, after_capture=False):
            self.ui.require(self.state() == state, 'target')
            self.ui.require(not self.trace()['events'], 'trace')
            return self.ui.read('[window.modelVisit.paint(), window.modelVisit.geometry()]')

        self.ui.frame(name, initial[0], measure, facts_for_frame(state, len(self.gestures)))
        return state


FIELDS = ('main', 'route', 'focused', 'rows', 'owners', 'setup', 'proof', 'clean', 'pending', 'messages',
          'statusId', 'contextIds', 'trial', 'trialIds')


def facts_for_frame(state, inputs):
    return {**{field: state[field] for field in FIELDS}, 'inputCount':inputs, 'callCount':len(state['calls']),
            'controls':state['controls']}


def expected_facts(name, source):
    active = source in ACTIVE
    route = ('today' if name == 'today' else 'settings' if name in ('settings','returned','finished-back')
             else 'connections')
    rows = route == 'connections' and source != 'departure'
    setup = name in ('editor','discovery','cancel')
    proof = rows and not setup and source != 'foreign'
    answer = 'pending' if name == 'pending' else 'matched' if active and name in (
        'answer', *START, *STOP, 'back') else 'empty'
    trial = 'none'
    if route == 'connections' and source in TRIAL:
        trial = {'checking':'checking', 'stop':'checking', 'stopping':'stopping', 'cancelled':'cancelled',
                 'back':'checking' if source == 'departure' else 'cancelled',
                 'reopened':'retiring' if source == 'departure' else 'ready',
                 'retiring':'retiring','polling':'polling'}.get(name,'ready')
    if name in ('today','settings'):
        count = 1
    elif name in REOPEN or name in RETIRE:
        count = len(commands(source)) - int(source == 'departure' and name in ('reopened','retiring'))
    elif source == 'departure':
        count = 6 if name == 'returned' else 5 if name in ('checking','back') else 4
    elif source == 'matched' and name in ('checking', *STOP, 'back','returned'):
        count = 6 if name in ('checking','stop') else 7
    else:
        count = 5 if active and name in ('pending','answer','back','returned', *START) else 4
    return {'route':route, 'rows':rows, 'setup':setup, 'proof':proof, 'clean':not proof, 'trial':trial,
            'pending':name == 'pending', 'messages':['empty',answer] if proof else [None,None] if rows else [],
            'callCount':count}


def valid_frame_facts(value, name, product, source):
    if (type(value) is not dict or value.keys() != {*FIELDS,'inputCount','callCount','controls'}
            or name not in frame_names(product,source) or not integer(value['main']) or not integer(value['focused'])
            or not integer(value['inputCount'],0,MAX_INPUT) or type(value['owners']) is not list
            or type(value['controls']) is not dict or value['controls'].keys() != set(CONTROLS)):
        return False
    expected = expected_facts(name,source)
    if any(type(value[k]) is not type(v) or value[k] != v for k,v in expected.items()):
        return False
    required = {'settings','heading'}
    if value['route'] == 'connections':
        required.update(('back','setup'))
    if value['trial'] != 'none':
        required.update(('instructions','start'))
        if name in ('checking',*STOP) or name == 'back' and source == 'departure':
            required.add('stop')
    if value['rows']:
        required.update(('back','setup','firstDisconnect','secondDisconnect'))
    if value['setup']:
        required.update(('port','find','cancel'))
    if value['proof']:
        required.update(('first','check'))
    if value['route'] == 'settings':
        required.add('connections')
    controls = value['controls']
    ids = [value['main'], *value['owners']]
    if type(value['trialIds']) is not list or len(value['trialIds']) != (4 if value['trial'] != 'none' else 0):
        return False
    ids.extend(value['trialIds'])
    if len(value['owners']) != (2 if value['rows'] else 0):
        return False
    if type(value['contextIds']) is not list or len(value['contextIds']) != (6 if value['proof'] else 0):
        return False
    ids.extend(value['contextIds'])
    if value['proof']:
        ids.append(value['statusId'])
    elif not integer(value['statusId'],0,0):
        return False
    for key,control in controls.items():
        if key not in required:
            if control is not None:
                return False
            continue
        held = (value['pending'] and key in ('first','check') or key == 'start' and value['trial'] in (
            'checking','stopping','retiring','polling') or key == 'stop' and value['trial'] in ('stopping','cancelled'))
        if (type(control) is not dict or control.keys() != {'id','disabled','held'} or control['disabled'] is not False
                or control['held'] is not held):
            return False
        ids.append(control['id'])
    return (all(integer(i) for i in ids) and len(ids) == len(set(ids))
            and controls[FRAME_FOCUS[name]]['id'] == value['focused'])


def mirrored_position(first, second):
    a, b = first['measurements'], second['measurements']
    return (a['scroll'][4:] == b['scroll'][4:] and a['viewport'] == b['viewport']
            and a['check']['box'] == b['check']['box']
            and [row[4:] for row in a['check']['scroll']] == [row[4:] for row in b['check']['scroll']])


def answer_fits(held, settled):
    """Use the painted answer, including every line, in both recorded viewports."""
    if not mirrored_position(held, settled):
        return False
    pending, answer = (row['measurements']['status'] for row in (held, settled))
    if not pending or not answer or pending['box'][:2] != answer['box'][:2]:
        return False
    if [v[4:] for v in pending['scroll']] != [v[4:] for v in answer['scroll']]:
        return False
    for row in (held, settled):
        view = row['measurements']
        width,height = view['viewport'][2:4]
        for field in ('check','status'):
            left,top,right,bottom = view[field]['clip']
            for x1,y1,x2,y2 in [answer['box'], *answer['lines']] if field == 'status' else [view[field]['box']]:
                if not (0 <= left <= x1 < x2 <= right <= width and 0 <= top <= y1 < y2 <= bottom <= height):
                    return False
    return True


def trial_start(journey):
    ui = journey.ui
    ui.phase('notice')
    state = journey.focus('instructions')
    previous = None
    for count in range(MAX_READING_KEYS+1):
        notice = ui.header_position('trialNotice',state)
        if previous:
            ui.require(reading_motion(previous,notice) and notice[1]-previous[1] == state['bounds'][1]-anchor,'geometry')
        if notice[1] >= 0:
            break
        ui.require(count < MAX_READING_KEYS and ui.appearance == 'doubled-dark','geometry')
        previous,anchor = notice,state['bounds'][1]
        state = journey.send('Up',state)
    journey.frame('instructions',state)
    start = journey.frame('start',journey.send('Tab',state,allow=('start',)))
    checking = journey.frame('checking',journey.activate(start,allow=('start',)))
    if journey.source == 'matched':
        stop = journey.frame('stop',journey.send('Tab',checking,allow=('stop',)))
        stopping = journey.frame('stopping',journey.activate(stop,allow=('stop',)))
        finish_trial(journey,stopping,False)


def finish_trial(journey, state, departure):
    ui = journey.ui
    def release(method, before, expected):
        ui.phase('release-'+method.lower())
        ui.require(journey.state() == before and not journey.trace()['events'],'event-owner')
        ui.require(ui.read(f'window.modelVisit.release{method}()') is True,'release')
        after = journey.ready(lambda s: s['trial'] == expected)
        ui.require(after['trialIds'] == state['trialIds'] and journey.owner(after) == journey.owner(state)
                   and not journey.trace()['events'],'target')
        return after
    result = release('Stop',state,'polling' if departure else 'cancelled')
    if departure:
        journey.frame('polling',result)
        result = release('Status',result,'ready')
    ui.require(release('Start',result,result['trial']) == result,'target')
    journey.frame('retired' if departure else 'cancelled',result)


def saved_rows(journey):
    ui,product,source = journey.ui,journey.product,journey.source
    require, ready = ui.require, journey.ready
    ready(lambda s: s['rows'] and s['calls'] == ['get_today', *READS])
    journey.frame('first-row', journey.focus('firstDisconnect'))
    journey.frame('second-row', journey.focus('secondDisconnect'))
    journey.fire('setup', frame='setup')
    journey.frame('editor', ready(lambda s: s['setup'] and journey.focuses(s,'port')))
    journey.frame('discovery', journey.focus('find'))
    journey.fire('cancel', frame='cancel')
    restored = journey.frame('restored',ready(lambda s: s['rows'] and journey.focuses(s,'setup')))
    require(not set(restored['owners']).intersection(ui.frames[4]['facts']['owners']), 'target')
    if source in ACTIVE:
        # Visit each header with its own check focused. Read upward only while
        # the header starts above the compact viewport, then Tab back to check.
        for name,field in HEADERS.items():
            ui.phase('choose')
            state = journey.focus(CHECK[name],reverse=True)
            prior = None
            for count in range(MAX_READING_KEYS+1):
                require(state['proof'] and state['contextIds'] == restored['contextIds']
                        and state['owners'] == restored['owners'] and state['controls'] == restored['controls']
                        and state['statusId'] == restored['statusId'], 'target')
                current = ui.header_position(field,state)
                if prior:
                    require(reading_motion(prior,current) and current[1]-prior[1] == state['bounds'][1]-anchor, 'geometry')
                if current[1] >= 0:
                    break
                require(count < MAX_READING_KEYS and ui.appearance == 'doubled-dark','geometry')
                prior,anchor = current,state['bounds'][1]
                state = journey.send('Up',state)
            journey.frame(name,state)
        focused = journey.focus('check')
        if pointer_count(product, source, ui.appearance):
            require(journey.gestures and forward_owner(journey.gestures[-1], restored['controls']), 'target')
        action = journey.frame('action',focused)
        require(action['contextIds'] == restored['contextIds'] and action['owners'] == restored['owners']
                and action['controls'] == restored['controls'] and action['statusId'] == restored['statusId'],'target')
        journey.activate(action,key='primary' if ui.appearance == 'doubled-dark' else 'Return',allow=('check',))
        held = ready(lambda s: s['pending'] and s['messages'] == ['empty','pending'])
        require(same_row(action,held),'target')
        journey.frame('pending',held)
        ui.phase('release')
        ui.owner()
        require(journey.state() == held,'event-owner')
        require(not journey.trace()['events'],'trace')
        require(ui.read('window.modelVisit.release()') is True,'release')
        settled = ready(lambda s: not s['pending'] and s['messages'] == ['empty','matched'])
        require(same_row(held,settled) and settled['calls'] == held['calls'],'target')
        journey.frame('answer',settled)
        require(answer_fits(ui.frames[-2],ui.frames[-1]),'geometry')
    ui.phase('back')
    if pointer_count(product, source, ui.appearance):
        journey.return_from_check(action, held, settled)


def visit(ui, product, source):
    journey = Journey(ui, product, source)
    ui.progress = journey
    require, ready = ui.require, journey.ready
    ui.phase('opening')
    ready(lambda state: state['route'] == 'today' and state['calls'] == ['get_today'])
    require(ui.appearance_ready(), 'geometry')
    journey.fire('settings', frame='today')
    journey.fire('connections', frame='settings')
    if source == 'departure':
        ready(lambda s: s['trial'] == 'ready' and s['calls'] == ['get_today',*READS] and s['controls']['setup'])
    else:
        saved_rows(journey)
    if source in TRIAL:
        trial_start(journey)
    ui.phase('back')
    journey.activate(journey.frame('back',journey.focus('back',reverse=True)))
    returned = journey.frame('returned',ready(lambda s: s['route'] == 'settings' and journey.focuses(s,'connections')))
    if source in (*ACTIVE,'departure'):
        journey.activate(returned)
        journey.frame('reopened',ready(lambda s: s['calls'] == commands(source)[:expected_facts('reopened',source)['callCount']]
                                       and (s['rows'] or source == 'departure' and s['controls']['setup'])
                                       and journey.focuses(s,'heading')))
        if source == 'departure':
            retiring = journey.frame('retiring',journey.focus('start',held=True))
            finish_trial(journey,retiring,True)
            ui.phase('back')
            journey.activate(journey.frame('final-back',journey.focus('back',reverse=True)))
        else:
            journey.fire('back',frame='final-back')
        returned = journey.frame('finished-back',ready(lambda s: s['route'] == 'settings' and journey.focuses(s,'connections')))
    require(not journey.trace()['events'],'trace')
    require(valid_gestures(journey.gestures,product,source,ui.appearance),'continuity')
    require(valid_calls(returned['calls'],product,source,complete=True),'call')
    return {'calls':returned['calls'],'keys':journey.gestures}


def same_row(a,b):
    return (a['owners'] == b['owners'] and a['contextIds'] == b['contextIds']
            and a['statusId'] == b['statusId'] and a['focused'] == b['focused']
            and all(a['controls'][key]['id'] == b['controls'][key]['id'] for key in ('first','check','firstDisconnect')))


if __name__ == '__main__':
    sys.exit(x11_release_code() if sys.argv[1:] == ['--read-key-release'] else 83)
