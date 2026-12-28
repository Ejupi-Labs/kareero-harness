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
    'receipt-process', 'receipt-focus', 'receipt-ancestry', 'receipt-changed', 'receipt-readback')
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
    # WebKit may include the native bullet and the embedded button in a list item.
    values = set()
    for value in (row['name'], row['text']):
        if row['role'] == 'list item':
            value = value.removeprefix('•').removesuffix('\ufffc').strip()
        if value:
            values.add(value)
    return values


def _ordered(rows, labels, reason):
    cursor = -1
    for label in labels:
        positions = [i for i, row in enumerate(rows) if i > cursor and 'VISIBLE' in row['states']
                     and row['role'] not in BUTTONS and label in _values(row)]
        require(positions and all(_values(rows[i]) == {label} for i in positions), reason)
        cursor = positions[0]


def _only_file(rows, label, reason):
    items = [row for row in rows if row['role'] == 'list item']
    require(len(items) == 1 and 'VISIBLE' in items[0]['states'] and _values(items[0]) == {label}, reason)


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
    _ordered(rows, ['Saved packet', title, 'Opportunity: ' + POSTING, source, member], SELECTION)
    end = rows.index(_button(rows, CHANNELS, SELECTION))
    start = _heading(rows, 'Saved packet', SELECTION)
    _only_file(rows[start:end], member, SELECTION)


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
                    'Documents selected for this attempt', member, 'Saved documents', 'synthetic.pdf · CV'], CHANNEL)
    require(not any(row['role'] in BUTTONS for row in view), CHANNEL)
    require(not any(value in ('Confirmed', 'Stopped', PENDING) or value.startswith(
        ('Provider receipt:', 'Destination:', 'The portal confirmed', 'Kareero could not refresh'))
        for row in rows for value in _values(row)), CHANNEL)
    attempts = [row for row in rows if any(value.startswith('Attempt:') for value in _values(row))]
    require(len(attempts) == 1 and _values(attempts[0]) == {attempt}, CHANNEL)
    for title in ('Last saved browser status', 'Unconfirmed', 'Documents selected for this attempt'):
        _heading(view, title, CHANNEL)
    split = _heading(view, 'Saved documents', CHANNEL)
    _only_file(view[:split], member, SELECTION)
    _only_file(view[split:], 'synthetic.pdf · CV', SELECTION)


def _evidence(rows, expected, step):
    reason = FAILURES[step]
    if step == 0:
        _ordered(rows, ['Today', GOAL], reason)
    elif step == 1:
        _ordered(rows, [GOAL, 'Campaign shortlist', POSTING, 'Eligible', 'jobs.lever.co'], reason)
        _heading(rows, POSTING, reason)
        require(sum('Eligible' in _values(row) for row in rows) == 1, reason)
    elif step == 2:
        _ordered(rows, ['Campaign document packet', 'Current eligible assessment.',
                        POSTING + ' · ' + _identity(expected, ' / ')], reason)
    elif step == 3:
        _ordered(rows, ['Prepare documents', 'Saved reviews and packets',
                        'Saved · Packet version ' + expected['packetVersionId'],
                        'CV · synthetic.pdf · Version ' + expected['fileVersionId']], reason)
    elif step in (4, 7):
        _packet(rows, expected)
        if step == 7:
            _evidence(rows, expected, 3)
            _button(rows, 'Open review · Saved · Packet version ' + expected['packetVersionId'], reason)
            require(not any(value.startswith(('Loading saved documents', 'Saved documents could not',
                                              'Saved documents are unavailable', 'Saved reviews are unavailable',
                                              'The refresh is unavailable'))
                            for row in rows for value in _values(row)), reason)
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


def _native(window, name, heading=False):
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
    require(target in focused, 'receipt-focus')
    for path in focused:
        if path != target:
            require(nodes[path][1] in ('document web', 'scroll pane'), 'receipt-focus')
            require(len(path) < len(target) and target[:len(path)] == path, 'receipt-ancestry')
    ancestors = {path[:i] for path in controls+feedback for i in range(len(path)+1)}
    documents = [path for path in ancestors if nodes[path][1] == 'document web']
    require(len(documents) == 1 and all(path[:len(documents[0])] == documents[0]
                                      for path in controls+feedback), 'receipt-ancestry')
    with _reading('receipt-ancestry'):
        for path in sorted(ancestors):
            node, role, owner = nodes[path]
            refresh(node)
            require(process(node) == owner, 'receipt-process')
            state = node.getState()
            require(not state.contains(at.STATE_DEFUNCT) and node.getRoleName() == role, 'receipt-changed')
            require(bool(state.contains(at.STATE_FOCUSED)) == (path in focused)
                    and not (path in focused and state.contains(at.STATE_EDITABLE)), 'receipt-focus')
            if path:
                parent = nodes[path[:-1]][0]
                require(parent.getChildAtIndex(path[-1]) == node, 'receipt-ancestry')
                returned = node.get_parent()
                if returned != parent:
                    bridge.observe(node, parent, returned, path[-1])
        bridge.verify(seen)
        refresh(desktop)
        require(desktop.getChildAtIndex(slot) == root, 'receipt-changed')
    window.active()
    shared = tuple(nodes[path][1] for path in focused if path != target)
    return nodes[target][0], nodes[feedback[0]][0] if feedback else None, nodes[documents[0]][0], shared


def _guard(window, expected, step, name, owner=None, *, heading=False):
    from installed_desktop_window import describe, in_view
    native = _native(window, name, heading)
    require(owner is None or owner == native[0], 'receipt-changed')
    import pyatspi as at
    with _reading('receipt-traversal'):
        rows = window.snapshot()
    _evidence(rows, expected, step)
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
        window.key('Return', FAILURES[6])
        _settle(transition, lambda: _drain(context), deadline)
        current = _guard(window, expected, 6, CHECK, owner[0])
        _drain(context)
        require(current == owner, 'receipt-changed')
        require(transition.settled() and time.monotonic() < deadline, 'receipt-settlement')
    finally:
        at.Registry.deregisterEventListener(listener, *transition.types)


def _ready(rows, name):
    return any(row['role'] in BUTTONS and row['name'] == name and ENABLED <= row['states'] for row in rows)


def _restored(rows, expected):
    # Remount can focus the retained review while both lists are still loading.
    buttons = [row for row in rows if row['role'] in BUTTONS and row['name'] == CHANNELS]
    require(len(buttons) <= 1, 'receipt-duplicate')
    if not buttons or not ENABLED | {'FOCUSED'} <= buttons[0]['states']:
        return False
    if any('Loading saved documents and reviews…' in _values(row) for row in rows):
        return False
    _evidence(rows, expected, 7)
    return True


def _visit(window, expected, mark):
    require(expected['publicationId'] == '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa', SELECTION)
    _viewport(window)
    review = 'Open review · Saved · Packet version ' + expected['packetVersionId']
    document = None

    def guard(step, name, *, heading=False):
        nonlocal document
        current = _guard(window, expected, step, name, heading=heading)
        require(document is None or document == current[2], 'receipt-changed')
        document = current[2]
        return current

    for step, name in enumerate((OPEN, PREPARE, DOCUMENTS, review, CHANNELS, CHECK)):
        reason = FAILURES[step]
        rows = window.wait(lambda tree: _ready(tree, name) and
                           (step != 5 or any('Unconfirmed' in _values(row) for row in tree)), reason)
        _evidence(rows, expected, step)
        if step == 5:
            guard(step, APPLY, heading=True)
        window.focus(name, BUTTONS, reason)
        owner = guard(step, name)
        mark(STEPS[step])
        if step == 5:
            _check(window, expected, owner)
            mark(STEPS[6])
        else:
            window.key('Return', reason)
    window.focus(BACK, BUTTONS, FAILURES[7])
    guard(6, BACK)
    window.key('Return', FAILURES[7])
    window.wait(lambda tree: _restored(tree, expected), FAILURES[7])
    guard(7, CHANNELS)
    mark(STEPS[7])


def visit(window, expected, mark):
    try:
        _visit(window, expected, mark)
    except CheckFailure:
        raise
    except Exception:
        raise CheckFailure(OWNER) from None
