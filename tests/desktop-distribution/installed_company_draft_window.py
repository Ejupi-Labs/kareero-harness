"""Drive the ordinary installed company note and open-application panels."""

import re
import time

from installed_applicant_check import CheckFailure, require


GOAL = 'Synthetic company writer goal'
COMPANY = 'Alder Works'
ORIGINAL = 'alder.example'
PEER = 'other-alder.example'
REASON = 'Vorrei conoscere l’officina.'
NOTE = 'I spoke with the workshop team.'
UNSAVED = 'My private change is only for this note.'
INTRODUCTIONS = ('I can help with shipment tracking.', 'I can coordinate a warehouse team.')
DESTINATION = 'jobs@alder.example'
INSTRUCTIONS = 'Send your CV to jobs@alder.example.'
WRITE_STEPS = ('company-identified', 'private-note-saved', 'dirty-note-discarded',
               'first-draft-saved', 'second-draft-saved', 'written-drafts-verified')
READ_STEPS = ('original-company-reopened', 'original-drafts-verified', 'original-note-verified', 'namesake-empty')
REASONS = frozenset('company-draft-' + stage for stage in (
    'documents', 'window', 'tree', 'control', 'focus', 'goal', 'company', 'note',
    'prepare', 'choice', 'review', 'save', 'history', 'peer',
))
BUTTONS = ('push button', 'button')
ENTRIES = ('entry', 'text', 'paragraph')
SELECTS = ('combo box',)
OPTIONS = ('menu item', 'list item', 'option', 'radio menu item', 'check menu item')
VISIBLE = {'VISIBLE', 'SHOWING'}
ENABLED = {'VISIBLE', 'ENABLED', 'SENSITIVE'}
UUID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}')


def need(condition, stage):
    require(condition, 'company-draft-' + stage)


def only(items, stage):
    items = list(items)
    need(len(items) == 1, stage)
    return items[0]


def validate_documents(documents):
    need(len(documents) == 2 and all(type(doc) is dict and set(doc) == {'filename', 'fileVersionId', 'contentDigest'}
         and doc['filename'] == 'CV.pdf' and UUID.fullmatch(doc['fileVersionId'])
         and re.fullmatch(r'[0-9a-f]{64}', doc['contentDigest']) for doc in documents)
         and all(documents[0][key] != documents[1][key] for key in ('fileVersionId', 'contentDigest')), 'documents')


def document_label(document):
    return f"{document['filename']} · Version {document['fileVersionId']}"


def history_label(document):
    return document_label(document) + f" · PDF · SHA-256 {document['contentDigest']}"


def values(row):
    return {value for value in (row['name'], row['text']) if value}


def inside(row, path):
    return row['path'][:len(path)] == path


def scope(tree, heading, stage):
    anchor = only((row for row in tree if row['role'] == 'heading' and heading in values(row)
                   and 'VISIBLE' in row['states']), stage)
    return [row for row in tree if inside(row, anchor['path'][:-1])]


def present(tree, value):
    return any(value in values(row) and 'VISIBLE' in row['states'] for row in tree)


def scoped_control(tree, heading, label, roles=BUTTONS):
    branch = scope(tree, heading, 'control') if heading else tree
    selected = only((row for row in branch if row['role'] in roles and row['name'] == label
                     and 'VISIBLE' in row['states']), 'control')
    need(ENABLED <= selected['states'], 'control')
    return selected


def option_distance(options, document, current):
    labels = [row['name'] for row in options]
    target = document_label(document)
    need(len(labels) == len(set(labels)) == 3 and labels[0] == 'Choose a CV version'
         and target in labels and current in labels, 'choice')
    return labels.index(target) - labels.index(current)


def history_matches(tree, documents):
    branch = scope(tree, 'Saved drafts', 'history')
    items = [row for row in branch if row['role'] == 'list item' and 'VISIBLE' in row['states']]
    need(len(items) == 2 and not any(inside(row, items[0]['path']) for row in items[1:]), 'history')
    for item, rev, doc, words in zip(items, (2, 1), reversed(documents), reversed(INTRODUCTIONS)):
        section = [row for row in branch if inside(row, item['path'])]
        revision = only((row for row in section if row['role'] == 'heading' and row['name'].startswith('Revision ')), 'history')
        need(revision['name'].startswith(f'Revision {rev} · ') and revision['name'].endswith(' UTC')
             and present(section, history_label(doc)) and present(section, words)
             and present(section, DESTINATION) and not present(section, NOTE)
             and not present(section, REASON), 'history')
    return True


def snapshot(app):
    import installed_applicant_window as desktop

    app.active()
    need(app.client()[2:] == (960, 700), 'window')
    records = []
    pid = app.process.pid

    def walk(node, path):
        need(node is not None and len(records) < 1600 and len(path) <= 48, 'tree')
        node.clear_cache()
        need(desktop.belongs(node.get_process_id(), pid), 'tree')
        count = node.childCount
        row = desktop.describe(node)
        row.update(path=path, identity=node)
        if row['role'] in SELECTS:
            label = desktop.relations(node, desktop.pyatspi.RELATION_LABELLED_BY)
            if label:
                row['name'] = label
            row['selected'] = set()
            try:
                selection = node.querySelection()
                size = selection.nSelectedChildren
                need(0 <= size <= 1, 'choice')
                for index in range(size):
                    child = selection.getSelectedChild(index)
                    row['selected'].add(desktop.normalize(child.name or desktop.get_text(child)))
            except desktop.ACCESS_ERRORS:
                pass
        if row['role'] in OPTIONS and node.getState().contains(desktop.pyatspi.STATE_SELECTED):
            row['states'].add('SELECTED')
        records.append(row)
        need(0 <= count <= 1600 - len(records), 'tree')
        children = [node.getChildAtIndex(index) for index in range(count)]
        start = len(records)
        for index, child in enumerate(children):
            walk(child, (*path, index))
        if row['role'] in SELECTS:
            row['selected'].update(option['name'] for option in records[start:]
                                   if option['role'] in OPTIONS and 'SELECTED' in option['states'])
        need(node.childCount == count, 'tree')

    try:
        display = desktop.pyatspi.Registry.getDesktop(0)
        count = display.childCount
        need(0 < count <= 64, 'tree')
        roots = [child for index in range(count) if (child := display.getChildAtIndex(index)) is not None
                 and desktop.belongs(child.get_process_id(), pid)]
        walk(only(roots, 'tree'), (0,))
        need(display.childCount == count, 'tree')
    except desktop.ACCESS_ERRORS:
        raise CheckFailure('company-draft-tree') from None
    app.active()
    bound = getattr(app, '_word_draft_company', None)
    if bound is not None:
        scope(records, bound, 'company')
    return records


def wait(app, inspect, stage):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        tree = snapshot(app)
        result = inspect(tree)
        need(time.monotonic() < deadline, stage)
        if result is not None:
            return result
        time.sleep(.10)
    raise CheckFailure('company-draft-' + stage)


def evidence(app, heading, stage, *words):
    def inspect(tree):
        if not any(row['role'] == 'heading' and heading in values(row) and 'VISIBLE' in row['states'] for row in tree):
            return None
        branch = scope(tree, heading, stage)
        return branch if all(present(branch, word) for word in words) else None

    return wait(app, inspect, stage)


def keyboard(app):
    import installed_applicant_window as desktop

    app.active()
    focused = desktop.input_command('xdotool', 'getwindowfocus', reason='company-draft-focus').strip()
    need(focused.isdecimal() and int(focused) == int(app.window, 16), 'focus')


def focus(app, heading, label, roles=BUTTONS):
    def lookup(tree):
        if heading and not any(row['role'] == 'heading' and heading in values(row)
                               and 'VISIBLE' in row['states'] for row in tree):
            return None
        branch = scope(tree, heading, 'control') if heading else tree
        if not any(row['role'] in roles and row['name'] == label and 'VISIBLE' in row['states'] for row in branch):
            return None
        return scoped_control(tree, heading, label, roles)

    before = wait(app, lookup, 'control')
    deadline = time.monotonic() + 24
    for _ in range(60):
        need(time.monotonic() < deadline, 'focus')
        tree = snapshot(app)
        current = scoped_control(tree, heading, label, roles)
        need(current['identity'] == before['identity'], 'focus')
        if 'FOCUSED' in current['states']:
            app.visible(current)
            keyboard(app)
            return current, tree
        keyboard(app)
        app.key('Tab')
        time.sleep(.06)
    raise CheckFailure('company-draft-focus')


def press(app, heading, label):
    focus(app, heading, label)
    app.key('Return')


def type_into(app, heading, label, text, *, replace=False):
    import installed_applicant_window as desktop

    focus(app, heading, label, ENTRIES)
    if replace:
        app.key('ctrl+a')
    field, _ = focus(app, heading, label, ENTRIES)
    need('EDITABLE' in field['states'], 'control')
    desktop.input_command('xdotool', 'type', '--clearmodifiers', '--delay', '12', text, reason='company-draft-control')
    wait(app, lambda tree: True if scoped_control(tree, heading, label, ENTRIES)['text'] == text else None, 'control')


def identity_label(domain):
    return f'{domain} · /works'


def company_heading(domain):
    return f'{COMPANY} · {identity_label(domain)}'


def open_company(app, domain):
    heading = company_heading(domain)
    def selected_label(tree):
        shelf = scope(tree, 'Followed companies', 'company')
        if not present(shelf, GOAL):
            return None
        found = {}
        for candidate in (ORIGINAL, PEER):
            rows = [row for row in shelf if row['role'] in BUTTONS and 'VISIBLE' in row['states']
                    and row['name'] in (f'{COMPANY} {identity_label(candidate)}', company_heading(candidate))]
            need(len(rows) <= 1, 'company')
            if rows:
                found[candidate] = rows[0]['name']
        return found.get(domain) if len(found) == 2 else None

    label = wait(app, selected_label, 'company')
    press(app, 'Followed companies', label)
    evidence(app, heading, 'company', identity_label(domain), 'Original source confirmed.')
    app._word_draft_company = heading
    return heading


def open_goal(app):
    press(app, 'Today', f'Open goal, {GOAL}, Most recent goal')
    press(app, GOAL, 'Followed companies')
    return open_company(app, ORIGINAL)


def private_save(app, company):
    press(app, company, 'Open private note')
    evidence(app, 'Private note', 'note', 'No private note saved.')
    press(app, 'Private note', 'Add note')
    type_into(app, 'Private note', 'Your private note', NOTE)
    press(app, 'Private note', 'Save note')
    evidence(app, 'Private note', 'note', NOTE, 'Private note saved.')


def discard_private_edit(app, company):
    press(app, 'Private note', 'Edit note')
    type_into(app, 'Private note', 'Your private note', UNSAVED, replace=True)
    press(app, company, 'Prepare an open application')
    evidence(app, 'Private note', 'note', 'Discard your unsaved note changes?')
    press(app, 'Private note', 'Keep editing')
    field, _ = focus(app, 'Private note', 'Your private note', ENTRIES)
    need(field['text'] == UNSAVED, 'note')
    press(app, 'Private note', 'Cancel')
    press(app, 'Private note', 'Discard changes')
    evidence(app, 'Private note', 'note', NOTE)


def choose_cv(app, documents, target, *, initial):
    heading = 'Write your introduction'
    control, tree = focus(app, heading, 'Your CV', SELECTS)
    options = [row for row in tree if inside(row, control['path']) and row['role'] in OPTIONS]
    expected_labels = {'Choose a CV version', *(document_label(item) for item in documents)}
    need(set(row['name'] for row in options) == expected_labels and len(options) == 3, 'choice')
    current = only(control['selected'], 'choice')
    need(current == initial, 'choice')
    distance = option_distance(options, target, current)
    labels = [row['name'] for row in options]
    direction = 1 if distance > 0 else -1
    for step in range(abs(distance)):
        app.key('Down' if distance > 0 else 'Up')
        expected = labels[labels.index(current) + direction * (step + 1)]
        def selected(tree):
            latest = scoped_control(tree, heading, 'Your CV', SELECTS)
            need('FOCUSED' in latest['states'], 'focus')
            return latest if latest['selected'] == {expected} else None
        wait(app, selected, 'choice')
        focus(app, heading, 'Your CV', SELECTS)


def save_introduction(app, company, documents, target, words, revision):
    editor, review = 'Write your introduction', 'Review your draft'
    press(app, company, 'Prepare an open application')
    branch = evidence(app, editor, 'prepare', 'Official application instructions', 'Observed',
                      'Nov 14, 2023', INSTRUCTIONS, DESTINATION)
    need(not any(present(branch, value) for value in (NOTE, UNSAVED, REASON)), 'prepare')
    field, _ = focus(app, editor, 'Your introduction', ENTRIES)
    need(field['text'] == '', 'prepare')
    choose_cv(app, documents, target, initial='Choose a CV version')
    type_into(app, editor, 'Your introduction', words)
    press(app, editor, 'Review draft')

    def reviewed():
        branch = evidence(app, review, 'review', words, document_label(target), DESTINATION)
        need(not any(present(branch, value) for value in (NOTE, UNSAVED, REASON)), 'review')

    reviewed()
    if revision == 1:
        press(app, review, 'Back to editing')
        field, _ = focus(app, editor, 'Your introduction', ENTRIES)
        need(field['text'] == words, 'review')
        choose_cv(app, documents, target, initial=document_label(target))
        press(app, editor, 'Review draft')
        reviewed()
    press(app, review, 'Save draft')
    evidence(app, 'Open application', 'save', 'Saved on this device. Nothing sent.', 'Draft result')
    result = scope(snapshot(app), 'Draft result', 'save')
    need(any(value.startswith(f'Revision {revision} · ') and value.endswith(' UTC')
             for row in result for value in values(row)), 'save')
    press(app, 'Draft result', 'Back to company')


def inspect_history(app, company, documents):
    press(app, company, 'Saved drafts')
    evidence(app, 'Saved drafts', 'history', *INTRODUCTIONS)
    history_matches(snapshot(app), documents)
    press(app, 'Saved drafts', 'Back to company')


def write_drafts(app, documents, observe):
    validate_documents(documents)
    company = open_goal(app)
    evidence(app, company, 'company', REASON)
    observe(WRITE_STEPS[0])
    private_save(app, company)
    observe(WRITE_STEPS[1])
    discard_private_edit(app, company)
    observe(WRITE_STEPS[2])
    save_introduction(app, company, documents, documents[0], INTRODUCTIONS[0], 1)
    observe(WRITE_STEPS[3])
    press(app, company, 'Read saved company evidence')
    evidence(app, company, 'company', REASON, 'Original source confirmed.')
    save_introduction(app, company, documents, documents[1], INTRODUCTIONS[1], 2)
    observe(WRITE_STEPS[4])
    inspect_history(app, company, documents)
    observe(WRITE_STEPS[5])


def read_drafts(app, documents, observe):
    validate_documents(documents)
    company = open_goal(app)
    evidence(app, company, 'company', REASON)
    observe(READ_STEPS[0])
    inspect_history(app, company, documents)
    observe(READ_STEPS[1])
    press(app, company, 'Open private note')
    evidence(app, 'Private note', 'note', NOTE)
    observe(READ_STEPS[2])
    press(app, 'Private note', 'Close private note')
    press(app, company, 'Go back to the list')
    app._word_draft_company = None
    peer = open_company(app, PEER)
    evidence(app, peer, 'peer', 'Application channel unknown')
    press(app, peer, 'Saved drafts')
    branch = evidence(app, 'Open application', 'peer', 'No drafts saved for this company and goal.')
    need(not any(present(branch, value) for value in INTRODUCTIONS), 'peer')
    press(app, 'Saved drafts', 'Back to company')
    press(app, peer, 'Open private note')
    evidence(app, 'Private note', 'peer', 'No private note saved.')
    observe(READ_STEPS[3])
