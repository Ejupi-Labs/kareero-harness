"""Visit a linked listing using only physical keys in its original window."""
from collections import Counter

FRAMES = ('group', 'assess', 'prepare', 'reverse-assess')
PHASES = ('today', 'recent', 'recent-empty', 'back', 'earlier-list', 'earlier',
          'earlier-linked', *FRAMES)
KEYS = ('Tab', 'Return', 'shift+Tab')
ROLES = ('recent', 'back', 'toggle', 'earlier', 'group', 'assess', 'prepare', 'other')
INTENTS = ('recent', 'back', 'toggle', 'earlier', 'group')
ACTIONS = (('Return', 'group', 'group'), ('Tab', 'group', 'assess'),
           ('Tab', 'assess', 'prepare'), ('shift+Tab', 'prepare', 'assess'))
REVERSE_KEYS = ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab')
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


def check_edges(edges, key, before, after, *, start, end):
    """Check all product events of a physical gesture, including original owners."""
    if type(edges) is not list or not integer(start, 0, 120_000_000) or not integer(end, start, 120_000_000):
        return False
    if key == 'shift+Tab':
        order = [('keydown', ('shift',), 'ShiftLeft', 16, True, before),
                 ('keydown', REVERSE_KEYS, 'Tab', 9, True, before),
                 ('keyup', REVERSE_KEYS, 'Tab', 9, True, after),
                 ('keyup', ('shift',), 'ShiftLeft', 16, False, after)]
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


def check_gestures(rows, frame_ids):
    if type(rows) is not list or not 8 <= len(rows) <= 78:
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
    if tuple(returns) != INTENTS or any(row[0] == 'shift+Tab' for row in rows[:-1]):
        return False
    group, assess, prepare = frame_ids
    return forward[-4:] == [(key, before, after, ids[0], ids[1])
                            for (key, before, after), ids in zip(ACTIONS,
                                ((group, group), (group, assess), (assess, prepare), (prepare, assess)), strict=True)]


class Journey:
    def __init__(self, ui):
        self.ui = ui
        self.offset = 0
        self.gestures = []
        self.original = None
        self.calls = None

    def state(self):
        value = self.ui.read('window.listingVisit?.inspect()')
        self.ui.require(type(value) is dict and value.get('document') is True
                        and value.get('refused') is False, 'document')
        return value

    def ready(self, predicate, reason):
        def read():
            state = self.state()
            return state if predicate(state) else None
        return self.ui.until(read, reason, 5)

    def trace(self):
        value = self.ui.read(f'window.listingVisit.trace({self.offset})')
        self.ui.require(type(value) is dict and value.get('refused') is False
                        and type(value.get('events')) is list and type(value.get('calls')) is list
                        and integer(value.get('observedAt'), 0, 120_000_000)
                        and value.get('count') == self.offset + len(value['events']), 'ledger')
        return value

    def shelf(self, state, focused, expanded):
        identity = state['identity']
        self.ui.require(state['route'] == 'earlier' and state['group'] == 'linked' and state['count'] == 1
                        and state['listing'] is True and state['expanded'] is expanded
                        and len(identity) == 10 and all(integer(item) for item in identity)
                        and len(set(identity)) == len(identity)
                        and self.original in (None, identity)
                        and state['focus'] == focused and state['controls'][focused]['visible'] is True
                        and state['controls'][focused]['id'] == state['focused'], 'listing')
        return identity

    def send(self, key, before, *, expect=None):
        start = None

        def preflight():
            nonlocal start
            current = self.state()
            self.ui.require(current == before, 'target')
            ledger = self.trace()
            self.ui.require(not ledger['events'] and (self.calls is None or self.calls == ledger['calls']), 'ledger')
            start = ledger['observedAt']

        def reverse_edge(role):
            self.shelf(self.state(), role, True)
            self.ui.require(self.trace()['calls'] == self.calls, 'ledger')

        preflight()
        self.ui.key(key, preflight, reverse_edge if key == 'shift+Tab' else None)
        after = self.state()
        self.ui.require(integer(before['focused']) and integer(after['focused'])
                        and (expect is None or after['focus'] == expect), 'target')
        trace = self.trace()
        owners = ((before['focus'], before['focused']), (after['focus'], after['focused']))
        # During a route activation the release may still belong to the outgoing
        # button if the product moves focus after the physical key sequence.
        bounds = {'start': start, 'end': trace['observedAt']}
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

    def check_frozen_trace(self):
        trace = self.trace()
        self.ui.require(not trace['events'] and trace['calls'] == self.calls, 'ledger')

    def capture(self, name, role):
        self.ui.phase(name)
        def snapshot():
            state = self.state()
            self.shelf(state, role, True)
            self.check_frozen_trace()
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
        for (key, before, after), name in zip(ACTIONS[1:], FRAMES[1:], strict=True):
            self.ui.phase(name)
            state = self.state()
            self.shelf(state, before, True)
            self.send(key, state, expect=after)
            self.capture(name, after)
        self.check_frozen_trace()
        focus_ids = [self.original[index] for index in (3, 8, 9)]
        self.ui.require(check_gestures(self.gestures, focus_ids), 'ledger')
        return {'calls': self.calls, 'keys': self.gestures, 'focusIds': focus_ids}


def visit(ui):
    return Journey(ui).run()
