"""One keyboard-only visit to an existing uncertain application on the private desktop."""
import time

from installed_inbox_check import CheckFailure, require


STEPS = ('receipt-today', 'receipt-shortlist', 'receipt-assessment', 'receipt-history',
         'receipt-packet', 'receipt-unconfirmed', 'receipt-rechecked', 'receipt-back')
FAILURES = tuple(step + '-unavailable' for step in STEPS) + (
    'receipt-owner', 'receipt-viewport', 'receipt-selection', 'receipt-channel',
    'receipt-transition', 'receipt-settlement', 'receipt-event')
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


def _focus(rows, title, viewport, visible, *, heading=False):
    roles = ('heading',) if heading else BUTTONS
    focused = [row for row in rows if 'FOCUSED' in row['states'] and
               (row['role'] in BUTTONS + ('heading',) or 'FOCUSABLE' in row['states'])]
    require(len(focused) == 1 and focused[0]['role'] in roles and visible(focused[0], viewport), OWNER)
    if heading:
        require(_values(focused[0]) == {title}, OWNER)
    else:
        require(_button(rows, title, OWNER) is focused[0], OWNER)
    return focused[0]


def _viewport(window):
    bounds = window.client()
    require(bounds[2:] == (960, 700), 'receipt-viewport')
    return bounds


def _native(window, name):
    """Retain the actual button across the final observation and the Return edge."""
    import pyatspi as at
    from installed_desktop_window import belongs, describe, in_view

    window.active()
    pid = window.process.pid
    desktop = at.Registry.getDesktop(0)
    controls, feedback = [], []
    visited = 0

    def walk(node, depth):
        nonlocal visited
        visited += 1
        require(visited <= 2200 and depth <= 55, OWNER)
        role = node.getRoleName()
        if role in BUTTONS or (name == CHECK and role == 'paragraph'):
            node.clear_cache()
            row = describe(node)
            if role in BUTTONS and row['name'] == name:
                controls.append(node)
            if role == 'paragraph' and UNCERTAIN in _values(row) and in_view(row, viewport):
                feedback.append(node)
        for index in range(node.childCount):
            walk(node.getChildAtIndex(index), depth+1)

    viewport = _viewport(window)
    for index in range(desktop.childCount):
        root = desktop.getChildAtIndex(index)
        if belongs(root.get_process_id(), pid):
            walk(root, 0)
    require(len(controls) == 1 and len(feedback) <= 1, OWNER)
    for node in controls + feedback:
        require(belongs(node.get_process_id(), pid) and not node.getState().contains(at.STATE_DEFUNCT), OWNER)
    window.active()
    return controls[0], feedback[0] if feedback else None


def _guard(window, expected, step, name, owner=None):
    from installed_desktop_window import describe, in_view
    native = _native(window, name)
    require(owner is None or owner == native[0], OWNER)
    rows = window.snapshot()
    _evidence(rows, expected, step)
    row = _focus(rows, name, _viewport(window), in_view)
    native[0].clear_cache()
    require(describe(native[0]) == row, OWNER)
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

    transition = _Transition(*owner)
    listener = transition.observe
    context = GLib.MainContext.default()
    at.Registry.registerEventListener(listener, *transition.types)
    try:
        _drain(context)
        require(_guard(window, expected, 5, CHECK, owner[0]) == owner, OWNER)
        _drain(context)
        require(not transition.invalid, 'receipt-event')
        deadline = time.monotonic() + 15
        transition.armed = True
        window.key('Return', FAILURES[6])
        _settle(transition, lambda: _drain(context), deadline)
        current = _guard(window, expected, 6, CHECK, owner[0])
        _drain(context)
        require(current == owner and transition.settled() and time.monotonic() < deadline, 'receipt-settlement')
    finally:
        at.Registry.deregisterEventListener(listener, *transition.types)


def _ready(rows, name):
    return any(row['role'] in BUTTONS and row['name'] == name and ENABLED <= row['states'] for row in rows)


def _restored(rows, expected):
    # Remount can focus the retained review while both lists are still loading.
    buttons = [row for row in rows if row['role'] in BUTTONS and row['name'] == CHANNELS]
    require(len(buttons) <= 1, OWNER)
    if not buttons or not ENABLED | {'FOCUSED'} <= buttons[0]['states']:
        return False
    if any('Loading saved documents and reviews…' in _values(row) for row in rows):
        return False
    _evidence(rows, expected, 7)
    return True


def _visit(window, expected, mark):
    from installed_desktop_window import in_view

    require(expected['publicationId'] == '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa', SELECTION)
    _viewport(window)
    review = 'Open review · Saved · Packet version ' + expected['packetVersionId']
    for step, name in enumerate((OPEN, PREPARE, DOCUMENTS, review, CHANNELS, CHECK)):
        reason = FAILURES[step]
        rows = window.wait(lambda tree: _ready(tree, name) and
                           (step != 5 or any('Unconfirmed' in _values(row) for row in tree)), reason)
        _evidence(rows, expected, step)
        if step == 5:
            _focus(rows, APPLY, _viewport(window), in_view, heading=True)
        window.focus(name, BUTTONS, reason)
        owner = _guard(window, expected, step, name)
        mark(STEPS[step])
        if step == 5:
            _check(window, expected, owner)
            mark(STEPS[6])
        else:
            window.key('Return', reason)
    window.focus(BACK, BUTTONS, FAILURES[7])
    _guard(window, expected, 6, BACK)
    window.key('Return', FAILURES[7])
    window.wait(lambda tree: _restored(tree, expected), FAILURES[7])
    _guard(window, expected, 7, CHANNELS)
    mark(STEPS[7])


def visit(window, expected, mark):
    try:
        _visit(window, expected, mark)
    except CheckFailure:
        raise
    except Exception:
        raise CheckFailure(OWNER) from None
