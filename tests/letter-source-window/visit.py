"""Follow the synthetic listing and inspect the chosen letter sources in the running renderer."""
import ctypes
import os
import subprocess
import sys
import time

CONTROLS = ('heading', 'goal', 'agent', 'shortlist', 'documents', 'role', 'prepare',
            'back', 'language', 'kind', 'first', 'second', 'review', 'check')
SOURCES = ('campaign', 'panta')
PRODUCTS = ('before', 'current')
FONTS = {'light': 16, 'doubled-dark': 32}
MAX_INPUT = 110
FACTS = ('first', 'second')
FACT_REASONS = ('fact-traversal', 'fact-owner', 'fact-geometry', 'fact-moved', 'fact-clip',
                'fact-covered', 'fact-preflight', 'fact-events', 'fact-restoration', 'fact-state', 'fact-review')
# Panta alone removes the first fact and adopts the second after a size refusal.
FACT_CHANGES = (('first', [False, False], [True, False]),
                ('first', [True, False], [False, False]),
                ('second', [False, False], [False, True]))
KEYBOARD_EDGES = {
    'Tab': ('tab', 'Tab', 9), 'Return': ('return', 'Enter', 13),
    'space': ('space', 'Space', 32), 'Home': ('home', 'Home', 36), 'End': ('end', 'End', 35),
    'BackSpace': ('backspace', 'Backspace', 8), 'i': ('i', 'KeyI', 73), 't': ('t', 'KeyT', 84),
    'f': ('f', 'KeyF', 70), 'r': ('r', 'KeyR', 82), 'minus': ('minus', 'Minus', 189),
    'shift+c': ('c', 'KeyC', 67), 'shift+h': ('h', 'KeyH', 72),
}
KEYS = (*KEYBOARD_EDGES, 'shift+Tab')
COMMON = {'today': 'goal', 'role': 'role', 'adopted': 'prepare', 'choices': 'kind'}
CHECK = {'action': 'check', 'checking': 'check'}
RECHECK = {'retry-action': 'check', 'retry-checking': 'check'}
FRAME_FOCUS = {**COMMON, 'unavailable': 'check', 'fact-required': 'check', 'selected': 'review', **CHECK, 'adjust': 'check',
               'corrected': 'check', **RECHECK, 'checked': 'check', 'changed': 'language', 'returned': 'prepare'}
FRAMES = tuple(FRAME_FOCUS)
PHASES = ('opening', 'language', 'selection', 'release', 'correction', 'back', *FRAMES)
PASSIVE = frozenset(('plugin:event|listen', 'list_goal_campaign_shortlist', 'get_goal_browser_listings',
                     'list_goal_manual_listings', 'list_goal_vacancies', 'get_goal_search', 'return_to_goal_search'))
MATERIAL = frozenset(('list_career_documents', 'list_campaign_materials', 'list_profile_facts'))
PORT = 'manage_goal_packet_candidate'
REVIEW = 'review_campaign_material'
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
FIRST_REASONS = ('first-replaced', 'first-owner-change', 'first-evidence', *(
    f'first-{outcome}-mouse-{mouse}-tab-{tab}-{motion}'
    for outcome in ('stationary', 'transient', 'different')
    for mouse in ('cancelled', 'uncancelled') for tab in ('cancelled', 'uncancelled')
    for motion in ('moved', 'still')))
REVERSE_REASONS = tuple('reverse-' + reason for reason in REVERSE_FAILURES) + tuple(
    f'reverse-{reason}-{position}' for reason in POSITIONAL_REVERSE_FAILURES for position in range(1, 5)
) + RELEASE_REASONS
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


def frame_names(product, source):
    if product == 'before':
        return (*COMMON, 'selected', 'returned')
    correction = ('adjust', 'corrected', *RECHECK) if source == 'panta' else ()
    return (*COMMON, 'unavailable', 'fact-required', 'selected', *CHECK, *correction,
            'checked', 'changed', 'returned')


def pointer_count(product, source, appearance):
    return (2 if source == 'panta' else 1) if product == 'current' and appearance == 'doubled-dark' else 0


def expected_checks(product, source):
    return (2 if source == 'panta' else 1) if product == 'current' else 0


def valid_calls(calls, product, source, *, complete):
    if (type(calls) is not list or not 1 <= len(calls) <= 28 or calls[0] != 'get_today'
            or any(type(call) is not str for call in calls)):
        return False
    tail = calls[1:]
    if not tail:
        return not complete
    if tail.pop(0) != 'open_saved_goal_entry':
        return False
    remaining = set(PASSIVE)
    while tail and tail[0] in remaining:
        remaining.remove(tail.pop(0))
    if remaining:
        return not complete and not tail
    # The lookup, adoption and packet reads precede the editor. Panta
    # additionally verifies the same candidate when preparation is opened.
    agent = ('plugin:event|unlisten', 'get_goal_agent_session', 'get_goal_agent_choices')
    packet = ('list_career_documents', 'list_campaign_document_packets')
    prefix = (*(agent if source == 'panta' else ()), PORT, PORT, *packet,
              *((PORT,) if source == 'panta' else ()))
    for name in prefix:
        if not tail:
            return not complete
        if tail.pop(0) != name:
            return False
    remaining = {*MATERIAL, 'read_campaign_cv_draft'}
    while remaining:
        if not tail:
            return not complete
        if tail[0] not in remaining:
            return False
        remaining.remove(tail.pop(0))
    ending = [REVIEW] * expected_checks(product, source) + list(packet)
    return tail == (ending if complete else ending[:len(tail)])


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
    if key not in KEYBOARD_EDGES or native != (key.startswith('shift+') and through is None):
        return False
    logical, code, number = KEYBOARD_EDGES[key]
    keys = [edge for edge in events if edge['kind'] != 'click']
    clicks = [edge for edge in events if edge['kind'] == 'click']
    shifted = key.startswith('shift+')
    expected = [('keydown', logical, code, number, shifted, before),
                ('keyup', logical, code, number, shifted, before if key == 'space' else after)]
    if shifted:
        expected = [('keydown', 'shift', 'ShiftLeft', 16, True, before), *expected,
                    ('keyup', 'shift', 'ShiftLeft', 16, False, after)]
    if through is not None:
        expected = expected[:through]
    if len(keys) != len(expected):
        return False
    for edge, (kind, name, physical, digit, shift, owner) in zip(keys, expected, strict=True):
        if (edge['kind'], edge['key'], edge['code'], edge['keyCode']) != (kind, name, physical, digit):
            return False
        if not (kind == 'keyup' and name == 'shift') and edge['shift'] is not shift:
            return False
        # A keyboard activation can destroy its trigger before release. It may
        # release to the pre-action owner or the exact live successor observed.
        if not owned(edge, owner) and not (key == 'Return' and kind == 'keyup' and owned(edge, before)):
            return False
    if key not in ('Return', 'space'):
        return not clicks
    return (len(clicks) == 1 and len(events) == 3 and owned(clicks[0], before)
            and clicks[0]['controlFocus'] and clicks[0]['buttons'] == 0 and clicks[0]['detail'] == 0 and not clicks[0]['shift']
            and events[1 if key == 'Return' else 2] is clicks[0])


def expected_actions(product, source, appearance):
    opening = ['goal', 'agent', 'documents', 'role', 'prepare'] if source == 'panta' else [
        'goal', 'shortlist', 'role', 'prepare']
    check = 'primary' if pointer_count(product, source, appearance) else 'Return'
    keys = ['f', 'r', 'minus', 'shift+c', 'shift+h'] if source == 'panta' else ['i', 't']
    actions = [('Return', name) for name in opening] + [('Home', 'kind')]
    actions += [(key, 'language') for key in keys] + [('space', 'first')]
    if product == 'current':
        actions += [(check, 'check')]
        if source == 'panta':
            actions += [('space', 'first'), ('space', 'second'), (check, 'check')]
        actions += [('End', 'language'), ('BackSpace', 'language')]
    return actions + [('Return', 'back')]


def valid_bounds(box):
    return (type(box) is list and len(box) == 4 and all(integer(x, -6400000, 6400000) for x in box)
            and box[0] < box[2] and box[1] < box[3])


def valid_caret(value, language, *, at_end):
    return (type(value) is list and len(value) == 2 and value[0] == language
            and type(value[1]) is list and len(value[1]) == 2
            and all(integer(index, 0, len(language)) for index in value[1])
            and value[1][0] <= value[1][1]
            and (not at_end or value[1] == [len(language)] * 2))


def exact_pair(value, expected):
    return type(value) is list and len(value) == 2 and all(a is b for a, b in zip(value, expected))


def valid_gestures(rows, product, source, appearance, *, complete=True):
    if type(rows) is not list or not int(complete) <= len(rows) <= MAX_INPUT:
        return False
    actions, previous, previous_key, observed_end = [], None, None, 0
    toggles = 0
    for row in rows:
        if (type(row) is not dict or row.keys() != {'key', 'before', 'after', 'start', 'end', 'point', 'native', 'events', 'fromBox', 'toBox', 'edit', 'fact'}
                or not valid_bounds(row['fromBox']) or not valid_bounds(row['toBox'])
                or type(row['key']) is not str or type(row['native']) is not bool
                or not integer(row['start'], observed_end, 120_000_000)
                or previous is not None and row['before'] != previous
                or not valid_edges(row['events'], row['key'], row['before'], row['after'],
                                   start=row['start'], end=row['end'], point=row['point'], native=row['native'])):
            return False
        if row['key'] == 'primary':
            left, top, right, bottom = row['fromBox']
            if row['point'] != [(left + right) // 128, (top + bottom) // 128]:
                return False
        fact = row['fact']
        if row['key'] == 'space':
            if toggles >= len(FACT_CHANGES):
                return False
            owner, prior, result = FACT_CHANGES[toggles]
            if (row['before'][0] != owner or type(fact) is not dict or fact.keys() != {'prior', 'result', 'sample'}
                    or not exact_pair(fact['prior'], prior) or not exact_pair(fact['result'], result)):
                return False
            toggles += 1
        elif fact is not None:
            return False
        erase = row['key'] == 'BackSpace'
        if erase != (previous_key == 'End'):
            return False
        edit = row['edit']
        if row['key'] in ('End', 'BackSpace'):
            language = 'fr-CH' if source == 'panta' else 'it'
            if (type(edit) is not list or len(edit) != 2 or not valid_caret(edit[0], language, at_end=erase)
                    or not valid_caret(edit[1], language[:-1] if erase else language, at_end=True)):
                return False
        elif edit is not None:
            return False
        if previous_key == 'primary' and (row['key'] != 'shift+Tab' or row['after'][0] != 'review'):
            return False
        observed_end, previous, previous_key = row['end'], row['after'], row['key']
        if row['key'] in ('Tab', 'shift+Tab'):
            if row['before'] == row['after'] or actions and actions[-1] == ('Return', 'back'):
                return False
        else:
            if row['key'] != 'Return' and (row['after'][0] != row['before'][0] or
                    row['key'] != 'space' and row['after'] != row['before']):
                return False
            if row['before'][0] == 'check' and row['after'] != row['before']:
                return False
            actions.append((row['key'], row['before'][0]))
    expected = expected_actions(product, source, appearance)
    return (actions == expected and previous_key == 'Return' and previous[0] == 'prepare'
            if complete else actions == expected[:len(actions)])


def call_limit(rows, source):
    # The opener can still be settling when Return is released. Nothing may
    # issue a call for an action whose complete input has not been witnessed.
    amounts = {'goal': 1 + len(PASSIVE), 'agent': 3, 'documents': 1, 'shortlist': 1,
               'role': 3, 'prepare': len(MATERIAL) + 1 + int(source == 'panta'),
               'check': 1, 'back': 2}
    return 1 + sum(amounts[step['before'][0]] for step in rows if step['key'] in ('Return', 'primary'))


def shifted_state(before, fresh, key, position):
    if (fresh['calls'] != before['calls'] or fresh['main'] != before['main']
            or fresh['form'] != before['form'] or fresh['selected'] != before['selected']
            or fresh['checks'] != before['checks'] or fresh['pending'] != before['pending']):
        return False
    if key == 'shift+Tab' or position == 1:
        return all(fresh[field] == before[field] for field in ('language', 'controls', 'status', 'statusId'))
    # Typing in the existing language field retires just the result panel.
    prior, text = {'shift+c': ('fr-', 'fr-C'), 'shift+h': ('fr-C', 'fr-CH')}[key]
    if before['language'] != prior or fresh['language'] != text:
        return False
    current = before['controls']['check'] is not None
    if current:
        check = fresh['controls']['check']
        if (not check or check['disabled'] or not check['held'] or not fresh['description']
                or check['id'] == before['controls']['check']['id'] or fresh['statusId'] == before['statusId']
                or fresh['status'] != ('fact' if text == 'fr-CH' else 'language')):
            return False
    elif fresh['controls']['check'] is not None or fresh['status'] is not None:
        return False
    return all(fresh['controls'][name] == before['controls'][name] for name in CONTROLS if name != 'check')


def original_pair(before, after):
    return all(after['controls'][name] and after['controls'][name]['id'] == before['controls'][name]['id']
               for name in ('check', 'review'))


def first_return_issue(before, after, step, moved):
    if not original_pair(before, after):
        return 'first-replaced'
    if (type(step) is not dict or step.keys() != {'mouse', 'tab', 'focus', 'moved'}
            or any(type(step[k]) is not bool for k in ('mouse', 'tab', 'moved'))
            or step['focus'] not in ('check', 'between', 'review', 'transient')):
        return 'first-evidence'
    if after['focus'] not in ('check', 'review'):
        outcome = 'different'
    elif after['focused'] != before['controls'][after['focus']]['id']:
        return 'first-replaced'
    elif after['focus'] == 'review' and step['focus'] in ('check', 'between'):
        return 'first-evidence'
    elif step['focus'] != after['focus']:
        outcome = 'transient'
    elif after['focus'] == 'review':
        return None
    else:
        outcome = 'stationary'
    mouse, tab = ('cancelled' if step[k] else 'uncancelled' for k in ('mouse', 'tab'))
    motion = 'moved' if step['moved'] or moved else 'still'
    return f'first-{outcome}-mouse-{mouse}-tab-{tab}-{motion}'


class Journey:
    def __init__(self, ui, product, source):
        self.ui, self.product, self.source = ui, product, source
        self.appearance = ui.appearance
        self.offset = 0
        self.gestures = []
        self.calls = []
        self.main = None

    def state(self, failure='document', *, staged=False, first=False):
        value = self.ui.read('window.letterVisit?.inspect(true)' if first else 'window.letterVisit?.inspect()')
        self.ui.require(type(value) is dict and value.get('document') is True and value.get('failed') is False,
                        failure)
        calls = value['calls']
        self.ui.require(valid_calls(calls, self.product, self.source, complete=False)
                        and calls[:len(self.calls)] == self.calls, 'call')
        self.ui.require(integer(value.get('main')) and (self.main is None or value['main'] == self.main), 'route')
        self.ui.require(valid_bounds(value.get('bounds')), 'geometry')
        self.ui.require(valid_owner(self.owner(value)), 'event-owner')
        if not staged:
            self.ui.require(not self.gestures or self.owner(value) == self.gestures[-1]['after'], 'continuity')
            self.ui.require(len(calls) <= call_limit(self.gestures, self.source), 'call')
            self.calls = calls
        self.main = value['main']
        return value

    def ready(self, predicate, reason='content'):
        def read():
            state = self.state()
            return state if predicate(state) else None
        return self.ui.until(read, reason, 5)

    def trace(self):
        result = self.ui.read(f'window.letterVisit.trace({self.offset})')
        self.ui.require(type(result) is dict and result.keys() == {'events', 'count', 'observedAt', 'failed'}
                        and result['failed'] is False and type(result['events']) is list
                        and integer(result['count'], 0, 360) and result['count'] == self.offset + len(result['events'])
                        and integer(result['observedAt'], 0, 120_000_000), 'trace')
        return result

    @staticmethod
    def owner(state):
        return [state['focus'], state['focused']]

    @staticmethod
    def focuses(state, name):
        target = state['controls'].get(name)
        return bool(target and not target['disabled'] and [name, target['id']] == Journey.owner(state))

    def verify_fact(self, state, name, pair, *, restored=False):
        controls = state['controls']
        self.ui.require(self.focuses(state, name) and not controls[name]['held']
                        and state['facts'] and state['letter'] and state['languageLabel']
                        and state['language'] == ('fr-CH' if self.source == 'panta' else 'it'),
                        'fact-restoration' if restored else 'fact-owner')
        self.ui.require(exact_pair(state['selected'], pair) and not state['pending'], 'fact-state')
        review = controls['review']
        self.ui.require(review and not review['disabled'] and review['held'] is (not any(pair)), 'fact-review')

    def return_from_check(self, action, held, answer):
        # Use the first step of the existing traversal, never a corrective key.
        target = action['controls']['review']
        self.ui.require(target and integer(target['id']) and not target['disabled'] and not target['held']
                        and self.gestures and self.gestures[-1]['key'] == 'primary'
                        and all(state['controls']['review'] == target and self.focuses(state, 'check')
                                and self.owner(state) == self.gestures[-1]['after']
                                for state in (action, held, answer)), 'target')
        self.send('shift+Tab', answer, allow=('review',))

    def commit(self, row, count, calls):
        # Keep the last proven prefix intact if any part of the next gesture fails.
        candidate = [*self.gestures, row]
        self.ui.require(not self.gestures or row['before'] == self.gestures[-1]['after'], 'continuity')
        if row['key'] in ('Tab', 'shift+Tab'):
            later = any(step['key'] == 'primary' for step in self.gestures[:-1])
            self.ui.require(row['before'] != row['after'], 'later-stationary' if later else 'stationary')
        if row['key'] == 'primary':
            left, top, right, bottom = row['fromBox']
            self.ui.require(row['point'] == [(left + right) // 128, (top + bottom) // 128], 'pointer-center')
        self.ui.require(valid_gestures(candidate, self.product, self.source, self.appearance, complete=False),
                        'continuity')
        self.ui.require(integer(count, 0, 360) and count == sum(len(step['events']) for step in candidate), 'trace')
        self.ui.require(valid_calls(calls, self.product, self.source, complete=False) and
                        calls[:len(self.calls)] == self.calls and len(calls) <= call_limit(candidate, self.source), 'call')
        self.gestures, self.offset, self.calls = candidate, count, calls

    def send(self, key, before, allow=None, *, traversal=None):
        self.ui.require(len(self.gestures) < MAX_INPUT and valid_owner(self.owner(before)), 'input')
        initial = self.owner(before)
        self.ui.require(not self.gestures or initial == self.gestures[-1].get('after'), 'continuity')
        edit = fact = None
        if key == 'space':
            count = sum(row['key'] == 'space' for row in self.gestures)
            limit = 3 if self.source == 'panta' and self.product == 'current' else 1
            self.ui.require(count < limit, 'fact-owner')
            name, prior, result = FACT_CHANGES[count]
            self.verify_fact(before, name, prior)
            fact = {'prior': before['selected'], 'sample': self.ui.measure_fact(before)}
        if key in ('End', 'BackSpace'):
            language = 'fr-CH' if self.source == 'panta' else 'it'
            edit = [[before['language'], before['caret']]]
            self.ui.require(valid_caret(edit[0], language, at_end=key == 'BackSpace')
                            and (key == 'End' or self.gestures and self.gestures[-1]['key'] == 'End'),
                            'target')
        if key not in ('Tab', 'shift+Tab'):
            index = sum(row['key'] not in ('Tab', 'shift+Tab') for row in self.gestures)
            actions = expected_actions(self.product, self.source, self.appearance)
            self.ui.require(index < len(actions) and actions[index] == (key, initial[0])
                            and self.focuses(before, initial[0])
                            and not before['controls'][initial[0]]['held'], 'fact-owner' if fact else 'target')
        start = None
        last_prefix = []
        release_proved = False
        settled = None
        first = bool(self.gestures and self.gestures[-1]['key'] == 'primary')
        moved = False

        def preflight():
            nonlocal start
            self.ui.require(self.state(staged=True) == before, 'fact-preflight' if fact else traversal or 'target')
            trace = self.trace()
            self.ui.require(not trace['events'], 'trace')
            start = trace['observedAt']
            return True

        def edge(position):
            nonlocal settled, release_proved, last_prefix, moved
            fresh = self.state(staged=True)
            self.ui.require(fresh['calls'] == before['calls'], 'call')
            if first:
                self.ui.require(original_pair(before, fresh), 'first-replaced')
                moved |= self.owner(fresh) == initial and fresh['bounds'] != before['bounds']
            self.ui.require(shifted_state(before, fresh, key, position), traversal or 'event-owner')
            trace = self.trace()
            result = trace['events']
            self.ui.require(result[:len(last_prefix)] == last_prefix and len(result) == position,
                            'trace')
            after = self.owner(fresh)
            if position == 2:
                settled = after
            expected = initial if position == 1 else settled
            if key != 'shift+Tab':
                expected = initial
            self.ui.require(after == expected, 'first-owner-change' if first else traversal or 'target')
            if key == 'shift+Tab':
                reason = reverse_issue(result, tuple(initial), tuple(after), start=start,
                                       end=trace['observedAt'], through=position)
                self.ui.require(exact_events(result, start, trace['observedAt']) and reason is None,
                                reason or 'edge')
            else:
                self.ui.require(valid_edges(result, key, initial, initial, start=start,
                                            end=trace['observedAt'], through=position), 'edge')
            if position == 4:
                self.ui.owner()
                native = native_release(self.ui.deadline)
                self.ui.owner()
                issue = native if native in ('mask', 'keys') else 'unavailable'
                self.ui.require(native == 'released', f'reverse-release-{issue}-4' if key == 'shift+Tab' else 'input')
                repeated = self.trace()
                self.ui.require(repeated['events'] == result, 'reverse-release-trace-4')
                self.ui.require(self.state(staged=True) == fresh, 'event-owner')
                release_proved = True
            last_prefix = result

        point = self.ui.primary_check(preflight) if key == 'primary' else None
        if key != 'primary':
            self.ui.key(key, preflight, edge)
        after = self.state('fact-events' if fact else 'document', staged=True, first=first)
        if first:
            moved |= self.owner(after) == initial and after['bounds'] != before['bounds']
            issue = first_return_issue(before, after, after.pop('step', None), moved)
            self.ui.require(issue is None, issue or 'first-evidence')
        self.ui.require(allow is None or after['focus'] in allow, 'fact-restoration' if fact else 'target')
        trace = self.trace()
        self.ui.require(trace['events'][:len(last_prefix)] == last_prefix, 'trace')
        self.ui.require(valid_edges(trace['events'], key, initial, self.owner(after), start=start,
                                        end=trace['observedAt'], point=point, native=release_proved),
                        'fact-events' if fact else 'edge')
        if fact:
            self.verify_fact(after, name, result, restored=True)
            fact['result'] = after['selected']
        if key not in ('Return', 'primary'):
            self.ui.require(after['calls'] == before['calls'] and after['checks'] == before['checks'],
                            'call')
        if edit is not None:
            edit.append([after['language'], after['caret']])
            self.ui.require(valid_caret(edit[1], language if key == 'End' else language[:-1], at_end=True),
                            'target')
            if key == 'End':
                self.ui.require(after == {**before, 'caret': after['caret']}, 'target')
        if first:
            self.ui.require(key == 'shift+Tab' and self.focuses(after, 'review')
                            and after['controls']['review'] == before['controls']['review'], 'event-owner')
        self.commit({'key': key, 'before': initial, 'after': self.owner(after), 'start': start,
                              'end': trace['observedAt'], 'point': point, 'native': release_proved,
                              'events': trace['events'], 'fromBox': before['bounds'], 'toBox': after['bounds'],
                              'edit': edit, 'fact': fact}, trace['count'], after['calls'])
        return after

    def focus(self, name, *, reverse=False, held=False):
        failure = 'fact-review' if name == 'review' else 'fact-traversal' if name in FACTS else None
        first = self.ready(lambda s: s['controls'].get(name), failure or 'content')
        target = first['controls'][name]
        self.ui.require(not target['disabled'] and target['held'] is held, failure or 'target')
        seen = set()
        state = first
        for _ in range(30):
            self.ui.require(state['controls'].get(name) == target, failure or 'target')
            if self.focuses(state, name):
                return state
            self.ui.require(state['focused'] not in seen, failure or 'focus-order')
            seen.add(state['focused'])
            state = self.send('shift+Tab' if reverse else 'Tab', state, traversal=failure)
        self.ui.require(False, failure or 'focus-order')

    def fire(self, name, *, frame=None, allow=None):
        state = self.focus(name)
        if frame:
            state = self.frame(frame, state)
        return self.activate(state, allow=allow)

    def activate(self, state, *, allow=None, key='Return'):
        if key != 'space':
            self.ui.require(self.ui.measure_now(state['focus']), 'target')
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
            return self.ui.read('[window.letterVisit.paint(), window.letterVisit.geometry()]')

        self.ui.frame(name, initial[0], measure, facts_for_frame(state, len(self.gestures)))
        return state


FRAME_FACT_FIELDS = ('main', 'form', 'focused', 'letter', 'languageLabel', 'facts', 'language', 'selected',
                     'status', 'statusId', 'descriptionId', 'atomic', 'description', 'checks', 'pending', 'bytes')


def facts_for_frame(state, inputs):
    return {**{field: state[field] for field in FRAME_FACT_FIELDS},
            'inputCount': inputs, 'callCount': len(state['calls']), 'check': state['controls']['check'],
            'reviewId': state['controls']['review']['id'] if state['controls']['review'] else 0,
            'reviewAvailable': bool(state['controls']['review'] and not state['controls']['review']['held']
                                    and not state['controls']['review']['disabled'])}


def expected_frame_facts(name, product, source):
    locale = 'fr-CH' if source == 'panta' else 'it'
    max_count = expected_checks(product, source)
    size = 87 if source == 'panta' else 69
    editor = name not in ('today', 'role', 'adopted', 'returned')
    checked = name in ('checked', 'changed', 'returned') and product == 'current'
    if name in ('checking', 'adjust', 'corrected', 'retry-action'):
        checks = 1
    elif name == 'retry-checking' or checked:
        checks = max_count
    else:
        checks = 0
    selected = [False, False]
    if name in ('selected', 'action', 'checking', 'adjust'):
        selected = [True, False]
    if name in ('corrected', 'retry-action', 'retry-checking', 'checked', 'changed'):
        selected = [source != 'panta', source == 'panta']
    status = (None if not editor or product == 'before' else {
        'choices': 'language', 'unavailable': 'language', 'fact-required': 'fact',
        'selected': 'ready', 'action': 'ready', 'checking': 'pending', 'adjust': 'fact-size',
        'corrected': 'ready', 'retry-action': 'ready', 'retry-checking': 'pending',
        'checked': 'checked-' + str(size), 'changed': 'language',
    }[name])
    language = None if not editor else '' if name in ('choices', 'unavailable') else (
        'fr-C' if source == 'panta' else 'i') if name == 'changed' else locale
    role_calls = 2 + len(PASSIVE) + (3 if source == 'panta' else 0) + 1
    editor_calls = role_calls + 3 + len(MATERIAL) + 1 + int(source == 'panta')
    call_count = {'today': 1, 'role': role_calls, 'adopted': role_calls + 3}.get(
        name, editor_calls + checks + (2 if name == 'returned' else 0))
    return {'callCount': call_count, 'reviewAvailable': any(selected) and (name != 'changed' or source == 'panta'),
            'letter': editor, 'languageLabel': editor, 'facts': editor, 'language': language,
            'selected': selected, 'status': status, 'atomic': editor and product == 'current',
            'description': editor and product == 'current', 'checks': checks,
            'pending': name in ('checking', 'retry-checking'), 'bytes': size if checked else None}


def valid_frame_facts(value, name, product, source):
    if (type(value) is not dict or value.keys() != {*FRAME_FACT_FIELDS, 'inputCount', 'callCount', 'check', 'reviewId', 'reviewAvailable'}
            or not integer(value['main']) or not integer(value['focused'])
            or not integer(value['inputCount'], 0, MAX_INPUT) or not integer(value['checks'], 0, 2)
            or not (value['bytes'] is None or integer(value['bytes'], 69, 87))
            or type(value['selected']) is not list or any(type(flag) is not bool for flag in value['selected'])):
        return False
    expected = expected_frame_facts(name, product, source)
    if any(value[key] != item or type(value[key]) is not type(item) for key, item in expected.items()):
        return False
    if not integer(value['form'], int(expected['letter']), 4096 if expected['letter'] else 0):
        return False
    if (not integer(value['reviewId'], int(expected['letter']), 4096 if expected['letter'] else 0)
            or name == 'selected' and value['reviewId'] != value['focused']):
        return False
    if not expected['description']:
        return (value['check'] is None and integer(value['statusId'], 0, 0)
                and integer(value['descriptionId'], 0, 0))
    check = value['check']
    return (integer(value['statusId']) and type(check) is dict and check.keys() == {'id', 'disabled', 'held'}
            and integer(check['id']) and integer(value['descriptionId'])
            and len({value['descriptionId'], value['statusId'], check['id'], value['form'], value['main'], value['reviewId']}) == 6
            and check['disabled'] is False
            and check['held'] is (name in ('choices', 'unavailable', 'fact-required', 'checking', 'retry-checking', 'changed'))
            and (FRAME_FOCUS[name] != 'check' or check['id'] == value['focused']))


def mirrored_position(first, second):
    a, b = first['measurements'], second['measurements']
    return (a['scroll'][4:] == b['scroll'][4:] and a['viewport'] == b['viewport']
            and all(a[key]['box'] == b[key]['box'] and
                    [row[4:] for row in a[key]['scroll']] == [row[4:] for row in b[key]['scroll']]
                    for key in ('check', 'status')))


def visit(ui, product, source):
    journey = Journey(ui, product, source)
    ui.progress = journey
    ready, require = journey.ready, ui.require
    current, panta = product == 'current', source == 'panta'
    language = 'fr-CH' if panta else 'it'
    ui.phase('opening')
    ready(lambda state: state['route'] == 'today' and state['controls'].get('goal') and state['calls'] == ['get_today'])
    require(ui.appearance_ready(), 'geometry')
    journey.fire('goal', frame='today')
    ui.phase('opening')
    ready(lambda state: state['route'] == 'goal' and set(PASSIVE) <= set(state['calls']))
    if panta:
        journey.fire('agent')
        journey.fire('documents')
    else:
        journey.fire('shortlist')
    journey.fire('role', frame='role')
    journey.fire('prepare', frame='adopted')
    ui.phase('language')
    ready(lambda state: state['letter'] and state['languageLabel'] and state['facts']
          and state['selected'] == [False, False] and bool(state['controls']['check']) is current)
    # Cover letter is the first option of the real native select. Issue Home
    # only on that exact control, and prove that the selected option is Cover letter.
    kind = journey.focus('kind')
    journey.send('Home', kind, allow=('kind',))
    journey.frame('choices', ready(lambda s: s['letter'] and journey.focuses(s, 'kind')))
    if current:
        journey.frame('unavailable', journey.focus('check', held=True))
    ui.phase('language')
    field = journey.focus('language', reverse=True)
    for symbol in (('f', 'r', 'minus', 'shift+c', 'shift+h') if panta else ('i', 't')):
        field = journey.send(symbol, field, allow=('language',))
    require(field['language'] == language and field['selected'] == [False, False], 'content')
    if current:
        journey.frame('fact-required', journey.focus('check', held=True))
    ui.phase('selection')
    journey.activate(journey.focus('first', reverse=current), key='space', allow=('first',))
    selected = journey.focus('review')
    require(selected['selected'] == [True, False] and selected['checks'] == 0 and not selected['pending'], 'fact-state')
    journey.frame('selected', selected)

    def check(index, fact, answer, prior):
        prefix = 'retry-' if index == 2 else ''
        action_name, pending_name = prefix + 'action', prefix + 'checking'
        action = journey.frame(action_name, journey.focus('check'))
        expected = [fact == 'first', fact == 'second']
        require(action['checks'] == index - 1 and action['selected'] == expected and not action['pending'], 'content')
        key = 'primary' if ui.appearance == 'doubled-dark' else 'Return'
        if key == 'primary':
            review = action['controls']['review']
            require(review and not review['held'] and not review['disabled']
                    and prior['form'] == action['form'] and prior['controls']['review'] == review, 'target')
        journey.activate(action, allow=('check',), key=key)
        held = ready(lambda s: s['pending'] and s['checks'] == index and s['status'] == 'pending')
        require(held['selected'] == expected and held['form'] == action['form']
                and held['controls']['review'] == action['controls']['review']
                and held['descriptionId'] == action['descriptionId']
                and held['statusId'] == action['statusId'] and Journey.owner(held) == Journey.owner(action), 'target')
        journey.frame(pending_name, held)
        ui.phase('release')
        ui.owner()
        require(journey.state() == held, 'event-owner')
        require(not journey.trace()['events'], 'trace')
        require(ui.read('window.letterVisit.release()') is True, 'release')
        result = ready(lambda s: not s['pending'] and s['status'] == answer)
        require(result['selected'] == expected and result['form'] == held['form']
                and result['controls']['review'] == held['controls']['review']
                and result['descriptionId'] == held['descriptionId']
                and result['statusId'] == held['statusId'] and Journey.owner(result) == Journey.owner(held)
                and result['language'] == held['language'] and result['calls'] == held['calls'], 'target')
        journey.frame('adjust' if answer == 'fact-size' else 'checked', result)
        ui.phase('correction' if answer == 'fact-size' else 'language')
        if key == 'primary':
            journey.return_from_check(action, held, result)

    if current:
        check(1, 'first', 'fact-size' if panta else 'checked-69', selected)
        if panta:
            journey.activate(journey.focus('first', reverse=True), key='space', allow=('first',))
            ready(lambda s: s['selected'] == [False, False] and s['status'] == 'fact')
            journey.activate(journey.focus('second'), key='space', allow=('second',))
            corrected = journey.frame('corrected', journey.focus('check'))
            check(2, 'second', 'checked-87', corrected)
        field = journey.focus('language', reverse=True)
        # Reverse traversal may select all text. Collapse it with a native key
        # and recheck the same field and selection in the deletion preflight.
        end = journey.send('End', field, allow=('language',))
        changed = journey.send('BackSpace', end, allow=('language',))
        require(changed['language'] == language[:-1] and changed['statusId'] != field['statusId'], 'content')
        journey.frame('changed', changed)
    ui.phase('back')
    journey.activate(journey.focus('back', reverse=True))
    returned = ready(lambda state: not state['form'] and journey.focuses(state, 'prepare')
                     and valid_calls(state['calls'], product, source, complete=True))
    journey.frame('returned', returned)
    require(not journey.trace()['events'], 'trace')
    require(valid_gestures(journey.gestures, product, source, ui.appearance), 'continuity')
    return {'calls': returned['calls'], 'keys': journey.gestures}


if __name__ == '__main__':
    sys.exit(x11_release_code() if sys.argv[1:] == ['--read-key-release'] else 83)
