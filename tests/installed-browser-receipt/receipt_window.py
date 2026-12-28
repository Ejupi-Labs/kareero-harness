"""One keyboard-only visit to an existing uncertain application on the private desktop."""
from contextlib import contextmanager
import time

from installed_inbox_check import CheckFailure, require


STEPS = ('receipt-today', 'receipt-shortlist', 'receipt-assessment', 'receipt-history',
         'receipt-packet', 'receipt-unconfirmed', 'receipt-rechecked', 'receipt-back')
FAILURES = tuple(step + '-unavailable' for step in STEPS) + (
    'receipt-owner', 'receipt-viewport', 'receipt-selection', 'receipt-channel',
    'receipt-transition', 'receipt-settlement', 'receipt-event',
    'receipt-traversal', 'receipt-refresh', 'receipt-missing', 'receipt-duplicate',
    'receipt-process', 'receipt-focus', 'receipt-ancestry', 'receipt-changed', 'receipt-readback',
    'receipt-heading', 'receipt-status', 'receipt-item', 'receipt-marker', 'receipt-action', 'receipt-travel',
    'receipt-list-count', 'receipt-list-projection', 'receipt-list-ancestry', 'receipt-list-order',
    'receipt-list-visibility', 'receipt-item-leaves', 'receipt-item-empty', 'receipt-list-previous',
    'receipt-extra-child', 'receipt-extra-marker', 'receipt-extra-label', 'receipt-extra-text',
    'receipt-item-name-action', 'receipt-item-name-object', 'receipt-item-name-other',
    'receipt-item-text-action', 'receipt-item-text-object', 'receipt-item-text-other')
GOAL = 'Synthetic bakery goal'
POSTING = 'Synthetic bakery'
OPEN = 'Open goal, ' + GOAL + ', Most recent goal'
PREPARE = 'Prepare application'
DOCUMENTS = 'Review documents for this vacancy'
CHANNELS = 'Review application channels'
CHECK = 'Check browser status'
GMAIL = 'Review with Gmail'
BACK = 'Back to packet'
APPLY = 'Apply to this opportunity'
PENDING = 'Checking saved application status…'
UNCERTAIN = ('Kareero could not confirm what happened in the browser. '
             'Check the same attempt before taking further action.')
BUTTONS = ('button', 'push button')
ENABLED = {'VISIBLE', 'ENABLED', 'SENSITIVE'}
OWNER = 'receipt-owner'
SELECTION = 'receipt-selection'
CHANNEL = 'receipt-channel'
ITEM = 'receipt-item'
ACTION = 'receipt-action'
MARKER = 'receipt-marker'
OBJECT = '\ufffc'


def _button(rows, name, reason, *, disabled=False):
    found = [row for row in rows if row['role'] in BUTTONS and row['name'] == name]
    require(len(found) == 1, reason)
    row = found[0]
    if disabled:
        require('VISIBLE' in row['states'] and not row['states'] & {'ENABLED', 'SENSITIVE', 'FOCUSED'}, reason)
    else:
        require(ENABLED <= row['states'], reason)
    return row


def _values(row):
    return {row['name'], row['text']} - {''}


def _ordered(rows, labels, reason):
    cursor = -1
    for label in labels:
        positions = [i for i, row in enumerate(rows) if i > cursor and 'VISIBLE' in row['states']
                     and row['role'] not in BUTTONS and label in _values(row)]
        require(positions and all(_values(rows[i]) == {label} for i in positions), reason)
        cursor = positions[0]


def _residual(child, label, action):
    if child['role'] != 'text':
        return 'receipt-extra-child'
    values = _values(child)
    if values == {'•'}:
        return 'receipt-extra-marker'
    if values == {label} or action is not None and values == {DOCUMENTS}:
        return 'receipt-extra-label'
    return 'receipt-extra-text'


def _item(rows, label, action=None):
    """Only this one direct row can explain its embedded native objects."""
    lists = [row for row in rows if row['role'] == 'list']
    items = [row for row in rows if row['role'] == 'list item']
    require(len(lists) == len(items) == 1, 'receipt-list-count')
    owner, item = lists[0], items[0]
    path = owner['path']
    require(owner['count'] == 1, 'receipt-list-count')
    require(_values(owner) <= {OBJECT}, 'receipt-list-projection')
    require(item['path'] == path+(0,), 'receipt-list-ancestry')
    require(rows.index(item) == rows.index(owner)+1, 'receipt-list-order')
    branch = [row for row in rows if row['path'][:len(path)] == path]
    require(all('VISIBLE' in row['states'] and 'EDITABLE' not in row['states'] for row in branch),
            'receipt-list-visibility')
    children = branch[2:]
    require(item['count'] == len(children) and all(row['count'] == 0 for row in children)
            and [row['path'] for row in children] == [path+(0, i) for i in range(len(children))],
            'receipt-item-leaves')
    if action is not None:
        require(children and children[-1] is action and action['text'] in ('', DOCUMENTS), ACTION)
        children.pop()
    marker = bool(children and children[0]['role'] == 'text' and _values(children[0]) == {'•'})
    if marker:
        require(not children[0]['states'] & {'FOCUSED', 'FOCUSABLE'}, MARKER)
        children.pop(0)
    if children:
        raise CheckFailure(_residual(children[0], label, action))
    require(_values(item), 'receipt-item-empty')
    for field in ('name', 'text'):
        value = item[field]
        if value == '':
            continue
        if value.startswith(OBJECT):
            require(marker, MARKER)
            value = value[1:].lstrip()
        elif value.startswith('•'):
            value = value[1:].lstrip()
        if value.endswith(OBJECT):
            require(action is not None, ACTION)
            value = value[:-1].rstrip()
        if value != label:
            if action is not None and value in (label + DOCUMENTS, label + ' ' + DOCUMENTS):
                reason = 'action'
            else:
                reason = 'object' if OBJECT in value else 'other'
            raise CheckFailure('receipt-item-' + field + '-' + reason)
    return owner


def _previous(owner, offset=1):
    address = owner['path']
    require(address and address[-1] >= offset, 'receipt-list-previous')
    return address[:-1]+(address[-1]-offset,)


def _history(rows, expected):
    start = _heading(rows, 'Prepare documents', 'receipt-heading')
    history = _heading(rows, 'Saved reviews and packets', 'receipt-heading')
    require(start < history, 'receipt-heading')
    saved = 'Saved · Packet version ' + expected['packetVersionId']
    entries = [row for row in rows[history+1:] if row['role'] == 'paragraph' and saved in _values(row)]
    require(len(entries) == 1 and _values(entries[0]) == {saved} and 'VISIBLE' in entries[0]['states'], ITEM)
    action = _button(rows, 'Open review · ' + saved, ACTION)
    require(action['text'] in ('', 'Open review'), ACTION)
    members = _item(rows[history+1:], 'CV · synthetic.pdf · Version ' + expected['fileVersionId'])
    # WebKit can flatten the packet-record div. The three siblings keep
    # their order even in that projection. The button is outside the list.
    require(action['path'] == _previous(members) and entries[0]['path'] == _previous(members, 2)
            and rows.index(entries[0]) < rows.index(action) < rows.index(members), ACTION)


def _heading(rows, title, reason):
    found = [i for i, row in enumerate(rows) if row['role'] == 'heading' and title in _values(row)]
    require(len(found) == 1, reason)
    row = rows[found[0]]
    require('VISIBLE' in row['states'] and _values(row) == {title}, reason)
    return found[0]


def _identity(expected, separator):
    return separator.join(('lever', 'fixture', expected['publicationId']))


def _packet(rows, expected):
    title = 'Packet version ' + expected['packetVersionId']
    source = 'Verified source: lever · fixture · Posting reference: ' + expected['publicationId']
    member = 'synthetic.pdf · CV · Version ' + expected['fileVersionId'] + ' · ' + expected['fileSha256']
    channels = _button(rows, CHANNELS, ACTION)
    end = rows.index(channels)
    start = _heading(rows, 'Saved packet', 'receipt-heading')
    card = rows[start:end]
    members = _item(card, member)
    require(card[0]['path'] == _previous(members, 4)
            and channels['path'][:-1] == members['path'][:-1], SELECTION)
    for offset, label in enumerate((source, 'Opportunity: ' + POSTING, title), 1):
        matching = [row for row in card if row['path'] == _previous(members, offset)]
        require(len(matching) == 1 and matching[0]['role'] == 'paragraph'
                and 'VISIBLE' in matching[0]['states'] and _values(matching[0]) == {label}, SELECTION)


def _receipt(rows, expected):
    attempt = 'Attempt: ' + expected['attemptId']
    member = 'synthetic.pdf · CV · SHA-256 ' + expected['fileSha256']
    publication = 'Verified publication: ' + _identity(expected, ' · ')
    check = _button(rows, CHECK, CHANNEL)
    _button(rows, GMAIL, CHANNEL, disabled=True)
    back = _button(rows, BACK, CHANNEL)
    view = rows[rows.index(check)+1:rows.index(back)]
    _ordered(rows[:rows.index(check)], [APPLY, POSTING, publication, 'Browser form'], CHANNEL)
    _ordered(view, [UNCERTAIN, 'Last saved browser status', 'Unconfirmed', attempt,
                    'Documents selected for this attempt', 'Saved documents'], CHANNEL)
    require(not any(row['role'] in BUTTONS for row in view), CHANNEL)
    require(not any(value in ('Confirmed', 'Stopped', PENDING) or value.startswith(
        ('Provider receipt:', 'Destination:', 'The portal confirmed', 'Kareero could not refresh'))
        for row in rows for value in _values(row)), CHANNEL)
    attempts = [row for row in rows if any(value.startswith('Attempt:') for value in _values(row))]
    require(len(attempts) == 1 and _values(attempts[0]) == {attempt}, CHANNEL)
    for title in ('Last saved browser status', 'Unconfirmed', 'Documents selected for this attempt'):
        _heading(view, title, CHANNEL)
    split = _heading(view, 'Saved documents', CHANNEL)
    chosen = _heading(view, 'Documents selected for this attempt', CHANNEL)
    require(not any(row['role'] in ('list', 'list item') for row in view[:chosen]), CHANNEL)
    require(_previous(_item(view[chosen+1:split], member)) == view[chosen]['path'], 'receipt-list-previous')
    require(_previous(_item(view[split+1:], 'synthetic.pdf · CV')) == view[split]['path'], 'receipt-list-previous')


def _evidence(rows, expected, step):
    reason = FAILURES[step]
    if step == 0:
        _ordered(rows, ['Today', GOAL], reason)
    elif step == 1:
        _ordered(rows, [GOAL, 'Campaign shortlist', POSTING, 'Eligible', 'jobs.lever.co'], reason)
        _heading(rows, POSTING, reason)
        require(sum('Eligible' in _values(row) for row in rows) == 1, reason)
    elif step == 2:
        start = _heading(rows, 'Campaign document packet', 'receipt-heading')
        action = _button(rows, DOCUMENTS, ACTION)
        owner = _item(rows[start+1:], POSTING + ' · ' + _identity(expected, ' / '), action)
        status = [row for row in rows[start+1:rows.index(owner)] if row['path'] == _previous(owner)]
        require(len(status) == 1 and status[0]['role'] == 'paragraph' and 'VISIBLE' in status[0]['states']
                and _values(status[0]) == {'Current eligible assessment.'}, 'receipt-status')
    elif step == 3:
        _history(rows, expected)
    elif step in (4, 7):
        _packet(rows, expected)
        _history(rows, expected)
        if step == 7:
            require(not any(value.startswith(('Loading saved documents', 'Saved documents could not',
                                              'Saved documents are unavailable', 'Saved reviews are unavailable',
                                              'The refresh is unavailable'))
                            for row in rows for value in _values(row)), 'receipt-status')
    else:
        _receipt(rows, expected)


def _focus(rows, title, viewport, visible, *, heading=False, shared=()):
    roles = ('heading',) if heading else BUTTONS
    focused = [row for row in rows if 'FOCUSED' in row['states']]
    require(len(focused) == len(shared)+1 and focused[-1]['role'] in roles
            and all('EDITABLE' not in row['states'] for row in focused), 'receipt-focus')
    require(tuple(row['role'] for row in focused[:-1]) == shared, 'receipt-ancestry')
    target = focused[-1]
    require(visible(target, viewport), 'receipt-viewport')
    if heading:
        require(_values(target) == {title}, 'receipt-readback')
    else:
        require(_button(rows, title, 'receipt-readback') is target, 'receipt-focus')
    return target


def _viewport(window):
    bounds = window.client()
    require(bounds[2:] == (960, 700), 'receipt-viewport')
    return bounds


@contextmanager
def _reading(reason):
    try:
        yield
    except CheckFailure:
        raise
    except Exception:
        raise CheckFailure(reason) from None


def _native(window, name, heading=False, *, evidence=None, travel=False, readback=None):
    """Bind the focused action and every shared focus to one live document."""
    import pyatspi as at
    from installed_desktop_window import belongs, describe, in_view
    from installed_webkit_bridge import WebKitBridge

    window.active()
    pid = window.process.pid
    viewport = _viewport(window)
    bridge = WebKitBridge(pid, at)
    controls, feedback, focused = [], [], []
    nodes = {}
    counts = {}
    seen = set()

    def refresh(node):
        with _reading('receipt-refresh'):
            node.clear_cache()

    def process(node, *, candidate=False):
        with _reading('receipt-process'):
            owner = node.get_process_id()
            require(type(owner) is int and owner >= (0 if candidate else 2), 'receipt-process')
            return owner

    def walk(node, path):
        require(node is not None and len(nodes) < 2200 and len(path) <= 55, 'receipt-traversal')
        require(node not in seen, 'receipt-ancestry')
        seen.add(node)
        owner = process(node)
        require(belongs(owner, pid), 'receipt-process')
        refresh(node)
        require(process(node) == owner, 'receipt-process')
        role = node.getRoleName()
        state = node.getState()
        nodes[path] = node, role, owner
        if state.contains(at.STATE_FOCUSED):
            require(not state.contains(at.STATE_EDITABLE), 'receipt-focus')
            focused.append(path)
        if role in (('heading',) if heading else BUTTONS) or (name == CHECK and role == 'paragraph'):
            row = describe(node)
            if (heading and name in _values(row)) or (role in BUTTONS and row['name'] == name):
                controls.append(path)
            if role == 'paragraph' and UNCERTAIN in _values(row) and in_view(row, viewport):
                feedback.append(path)
        count = node.childCount
        require(type(count) is int and 0 <= count <= 2200, 'receipt-traversal')
        counts[path] = count
        for index in range(count):
            walk(node.getChildAtIndex(index), path+(index,))

    with _reading('receipt-traversal'):
        desktop = at.Registry.getDesktop(0)
        refresh(desktop)
        count = desktop.childCount
        require(type(count) is int and 0 <= count <= 2200, 'receipt-traversal')
        roots = []
        for index in range(count):
            root = desktop.getChildAtIndex(index)
            require(root is not None, 'receipt-traversal')
            if belongs(process(root, candidate=True), pid):
                roots.append((index, root))
        require(len(roots) == 1 and process(roots[0][1]) == pid, 'receipt-process')
        slot, root = roots[0]
        walk(root, ())
    require(controls, 'receipt-missing')
    require(len(controls) == 1 and len(feedback) <= 1, 'receipt-duplicate')
    target, = controls
    require(travel or target in focused, 'receipt-focus')
    current = focused[-1] if travel and focused else target
    for path in focused:
        if path != current:
            require(nodes[path][1] in ('document web', 'scroll pane'), 'receipt-focus')
            require(len(path) < len(current) and current[:len(path)] == path, 'receipt-ancestry')
    ancestors = {path[:i] for path in controls+feedback for i in range(len(path)+1)}
    documents = [path for path in ancestors if nodes[path][1] == 'document web']
    require(len(documents) == 1 and all(path[:len(documents[0])] == documents[0]
                                      for path in controls+feedback), 'receipt-ancestry')
    if evidence is not None:
        expected, step = evidence
        document = documents[0]
        require(current[:len(document)] == document or
                (nodes[current][1] == 'scroll pane' and document[:len(current)] == current), 'receipt-ancestry')
        require([path for path in nodes if nodes[path][1] == 'document web'] == [document], 'receipt-ancestry')
        with _reading('receipt-traversal'):
            projection = {path: describe(node) for path, (node, _, _) in nodes.items()
                          if path[:len(document)] == document}
        rows = [dict(row, path=path, count=counts[path]) for path, row in projection.items()]
        _evidence(rows, expected, step)
        if not heading:
            require(_button(rows, name, ACTION)['path'] == target, ACTION)
        if readback is not None:
            readback.extend(projection.values())
        ancestors.update(projection)
    with _reading('receipt-ancestry'):
        for path in sorted(ancestors):
            node, role, owner = nodes[path]
            refresh(node)
            require(process(node) == owner, 'receipt-process')
            state = node.getState()
            require(not state.contains(at.STATE_DEFUNCT) and node.getRoleName() == role, 'receipt-changed')
            require(node.childCount == counts[path], 'receipt-changed')
            require(bool(state.contains(at.STATE_FOCUSED)) == (path in focused)
                    and not (path in focused and state.contains(at.STATE_EDITABLE)), 'receipt-focus')
            if path:
                parent = nodes[path[:-1]][0]
                require(parent.getChildAtIndex(path[-1]) == node, 'receipt-ancestry')
                returned = node.get_parent()
                if returned != parent:
                    bridge.observe(node, parent, returned, path[-1])
            if evidence is not None and path in projection:
                require(describe(node) == projection[path], 'receipt-readback')
        bridge.verify(seen)
        refresh(desktop)
        require(desktop.getChildAtIndex(slot) == root, 'receipt-changed')
    window.active()
    if travel:
        return nodes[target][0], nodes[documents[0]][0], target in focused
    shared = tuple(nodes[path][1] for path in focused if path != target)
    return nodes[target][0], nodes[feedback[0]][0] if feedback else None, nodes[documents[0]][0], shared


def _guard(window, expected, step, name, owner=None, *, heading=False):
    from installed_desktop_window import describe, in_view
    readback = []
    native = _native(window, name, heading, evidence=(expected, step) if step >= 2 else None, readback=readback)
    require(owner is None or owner == native[0], 'receipt-changed')
    import pyatspi as at
    with _reading('receipt-traversal'):
        rows = window.snapshot()
    if step < 2:
        _evidence(rows, expected, step)
    else:
        roots = [index for index, row in enumerate(rows) if row['role'] == 'document web']
        require(readback and len(roots) == 1 and rows[roots[0]:roots[0]+len(readback)] == readback,
                'receipt-readback')
    row = _focus(rows, name, _viewport(window), in_view, heading=heading, shared=native[3])
    for node in (native[2], native[1], native[0]):
        if node is not None:
            with _reading('receipt-refresh'):
                node.clear_cache()
                require(not node.getState().contains(at.STATE_DEFUNCT), 'receipt-changed')
    with _reading('receipt-readback'):
        require(describe(native[0]) == row, 'receipt-readback')
    window.active()
    return native


class _Transition:
    """Only an owned disable/enable pair or exact progress and final insertions count."""
    types = ('object:state-changed:enabled', 'object:state-changed:sensitive', 'object:text-changed:insert')

    def __init__(self, button, paragraph):
        self.button = button
        self.paragraph = paragraph
        self.armed = False
        self.invalid = False
        self.pending = set()
        self.completed = set()
        self.count = 0

    def observe(self, event):
        try:
            if event.source is None or event.source not in (self.button, self.paragraph):
                return
            self.count += 1
            if self.count > 16 or not self.armed:
                self.invalid = True
                return
            kind = str.__str__(event.type)
            if event.source == self.button and kind in self.types[:2]:
                require(event.detail1 in (0, 1), OWNER)
                start = event.detail1 == 0
            elif event.source == self.paragraph and kind in (self.types[2], self.types[2]+':system'):
                require(event.detail1 == 0 and event.any_data in (PENDING, UNCERTAIN), OWNER)
                kind = self.types[2]
                start = event.any_data == PENDING
            else:
                return
            if start and kind not in self.pending:
                self.pending.add(kind)
            elif not start and kind in self.pending and kind not in self.completed:
                self.completed.add(kind)
            else:
                self.invalid = True
        except Exception:
            self.invalid = True

    def settled(self):
        require(not self.invalid, 'receipt-event')
        return bool(self.completed) and self.completed == self.pending


def _drain(context):
    for _ in range(256):
        if not context.pending():
            return
        context.iteration(False)
    raise CheckFailure('receipt-event')


def _settle(transition, drain, deadline):
    while time.monotonic() < deadline:
        drain()
        if transition.settled():
            require(time.monotonic() < deadline, 'receipt-settlement')
            return
        time.sleep(0.02)
    raise CheckFailure('receipt-settlement' if transition.pending else 'receipt-transition')


def _check(window, expected, owner):
    import pyatspi as at
    from gi.repository import GLib

    transition = _Transition(*owner[:2])
    listener = transition.observe
    context = GLib.MainContext.default()
    at.Registry.registerEventListener(listener, *transition.types)
    try:
        _drain(context)
        require(_guard(window, expected, 5, CHECK, owner[0]) == owner, 'receipt-changed')
        _drain(context)
        require(not transition.invalid, 'receipt-event')
        deadline = time.monotonic() + 15
        transition.armed = True
        window.key('Return', 'receipt-travel')
        _settle(transition, lambda: _drain(context), deadline)
        current = _guard(window, expected, 6, CHECK, owner[0])
        _drain(context)
        require(current == owner, 'receipt-changed')
        require(transition.settled() and time.monotonic() < deadline, 'receipt-settlement')
    finally:
        at.Registry.deregisterEventListener(listener, *transition.types)


def _ready(rows, name):
    return any(row['role'] in BUTTONS and row['name'] == name and ENABLED <= row['states'] for row in rows)


def _loaded(rows):
    # Remount can focus the retained review while both lists are still loading.
    buttons = [row for row in rows if row['role'] in BUTTONS and row['name'] == CHANNELS]
    require(len(buttons) <= 1, 'receipt-duplicate')
    if not buttons or not ENABLED | {'FOCUSED'} <= buttons[0]['states']:
        return False
    if any('Loading saved documents and reviews…' in _values(row) for row in rows):
        return False
    return True


def _travel(window, expected, step, name, document):
    """Same Tab and viewport limits as the stock window, with a bound item before each key."""
    reason = 'receipt-travel'
    if step < 2:
        window.focus(name, BUTTONS, reason)
        return None
    deadline = time.monotonic() + 28
    retained = None
    for _ in range(90):
        require(time.monotonic() < deadline, reason)
        target, actual, focused = _native(window, name, evidence=(expected, step), travel=True)
        require(actual == document and (retained is None or retained == target), 'receipt-changed')
        retained = target
        if focused:
            window.focused_in_view(name, BUTTONS, reason)
            return retained
        require(time.monotonic() < deadline, reason)
        window.key('Tab', reason)
        time.sleep(0.06)
    raise CheckFailure(reason)


def _visit(window, expected, mark):
    require(expected['publicationId'] == '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa', SELECTION)
    _viewport(window)
    review = 'Open review · Saved · Packet version ' + expected['packetVersionId']
    document = None

    def guard(step, name, owner=None, *, heading=False):
        nonlocal document
        current = _guard(window, expected, step, name, owner, heading=heading)
        require(document is None or document == current[2], 'receipt-changed')
        document = current[2]
        return current

    for step, name in enumerate((OPEN, PREPARE, DOCUMENTS, review, CHANNELS, CHECK)):
        reason = FAILURES[step]
        rows = window.wait(lambda tree: _ready(tree, name) and
                           (step != 5 or any('Unconfirmed' in _values(row) for row in tree)), reason)
        if step < 2:
            _evidence(rows, expected, step)
        if step == 5:
            guard(step, APPLY, heading=True)
        target = _travel(window, expected, step, name, document)
        owner = guard(step, name, target)
        mark(STEPS[step])
        if step == 5:
            _check(window, expected, owner)
            mark(STEPS[6])
        else:
            window.key('Return', 'receipt-travel')
    target = _travel(window, expected, 6, BACK, document)
    guard(6, BACK, target)
    window.key('Return', 'receipt-travel')
    window.wait(_loaded, FAILURES[7])
    guard(7, CHANNELS)
    mark(STEPS[7])


def visit(window, expected, mark):
    try:
        _visit(window, expected, mark)
    except CheckFailure:
        raise
    except Exception:
        raise CheckFailure(OWNER) from None
