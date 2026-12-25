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
NOTE_STEPS = ('open', 'add', 'editing', 'text-input', 'readback', 'save')
NOTE_PRIVACY = 'Only you see this note. Saving it has no effect on searches.'
TREE_SURFACES = ('today', 'goal-detail', 'followed-companies', 'company-detail', 'private-reason')
TREE_INVARIANTS = ('desktop', 'roots', 'node', 'owner', 'nodes', 'depth', 'inventory', 'read')
NOTE_FAULTS = ('control', 'focus', 'text', 'unconfirmed')
NOTE_REFUSALS = frozenset(f'company-draft-private-note-{step}-{fault}'
    for step in NOTE_STEPS for fault in (*NOTE_FAULTS, *(f'tree-{invariant}' for invariant in TREE_INVARIANTS)))
TREE_REFUSALS = {
    f'company-draft-tree-{visit}-{surface}-{invariant}': launch
    for visit, launch in (('writer', 'writing-window'), ('reader', 'reader-window'))
    for surface in TREE_SURFACES
    for invariant in TREE_INVARIANTS
}
NAMED_REGIONS = ('landmark', 'region', 'section')
TEXT_CUES = ('paragraph', 'text', 'static', 'status', 'status bar', 'section-text')
OPENING_GOAL = 'Opening goal'
ORIGINAL_SOURCE_CONFIRMED = 'Original source confirmed.'
COMPANY_DETAIL_UNAVAILABLE = 'The saved company evidence is unavailable.'
BUTTONS = ('push button', 'button')
ENTRIES = ('entry', 'text', 'paragraph')
SELECTS = ('combo box',)
OPTIONS = ('menu item', 'list item', 'option', 'radio menu item', 'check menu item')
VISIBLE = {'VISIBLE', 'SHOWING'}
ENABLED = {'VISIBLE', 'ENABLED', 'SENSITIVE'}
UUID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}')


class _UnscopedTreeFailure(CheckFailure):
    def __init__(self, invariant):
        super().__init__('company-draft-tree')
        self.invariant = invariant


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


def named_region(tree, heading, stage):
    region = only((row for row in tree if row['role'] in NAMED_REGIONS and row['name'] == heading
                   and 'VISIBLE' in row['states']), stage)
    anchor = only((row for row in tree if row['role'] == 'heading' and heading in values(row)
                   and 'VISIBLE' in row['states']), stage)
    need(region['path'] != anchor['path'] and inside(anchor, region['path']), stage)
    return region


def scope(tree, heading, stage):
    if isinstance(heading, tuple):
        company, _ = heading
        company_branch = scope(tree, company, stage)
        name = 'Private note for ' + company
        region = only((row for row in tree if row['role'] in NAMED_REGIONS and row['name'] == name
                       and 'VISIBLE' in row['states']), stage)
        need(region in company_branch, stage)
        branch = [row for row in company_branch if inside(row, region['path'])]
        only((row for row in branch if row['role'] == 'heading' and values(row) == {'Private note'}
              and 'VISIBLE' in row['states']), stage)
        return branch
    if heading == GOAL or heading in (company_heading(ORIGINAL), company_heading(PEER)):
        region = named_region(tree, heading, stage)
        need('BUSY' not in region['states'], stage)
        return [row for row in tree if inside(row, region['path'])]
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
    if isinstance(heading, tuple) and roles == ENTRIES:
        company, _ = heading
        description = company + ' ' + NOTE_PRIVACY
        need('EDITABLE' in selected['states'] and selected.get('description') == description, 'control')
        if 'identity' in selected:
            targets = selected['note_description_targets']
            local = [row for target in targets for row in branch
                     if row['identity'] == target and 'VISIBLE' in row['states']]
            need(len(targets) == len(local) == 2 and
                 [values(row) for row in local] == [{company}, {NOTE_PRIVACY}], 'control')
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


def snapshot(app, *, visit=None, surface=None):
    return capture_tree(app, visit=visit, surface=surface)


def destination_tree(app, *, visit, surface, deadline):
    return capture_tree(app, visit=visit, surface=surface, readiness_deadline=deadline)


def raw_note_value(desktop, node):
    try:
        count = node.queryText().characterCount
        if type(count) is not int or not 0 <= count <= 14000:
            return None
        value = desktop._writing_value(node)
        if isinstance(value, str) and len(value) == count and node.queryText().characterCount == count:
            return value
    except desktop.ACCESS_ERRORS:
        pass
    return None


def capture_tree(app, *, visit, surface, readiness_deadline=None):
    import installed_applicant_window as desktop

    readiness = readiness_deadline is not None
    scoped_tree = visit is not None or surface is not None
    need(not scoped_tree or (visit in ('writer', 'reader') and surface in TREE_SURFACES), 'tree')

    def check_tree(condition, invariant):
        if condition:
            return
        if scoped_tree:
            raise CheckFailure(f'company-draft-tree-{visit}-{surface}-{invariant}')
        raise _UnscopedTreeFailure(invariant) from None

    app.active()
    need(app.client()[2:] == (960, 700), 'window')
    records = []
    pid = app.process.pid

    visited = set()

    def inventory(node, count):
        children = [node.getChildAtIndex(index) for index in range(count)]
        if scoped_tree:
            check_tree(all(child is not None for child in children), 'node')
            check_tree(len(set(children)) == count, 'inventory')
        return children

    def inventory_unchanged(node, children):
        check_tree(node.childCount == len(children), 'inventory')
        if scoped_tree:
            check_tree(inventory(node, len(children)) == children, 'inventory')

    def walk(node, path, company_branch=False):
        check_tree(node is not None, 'node')
        check_tree(len(records) < 1600, 'nodes')
        check_tree(len(path) <= 48, 'depth')
        if scoped_tree:
            check_tree(node not in visited, 'inventory')
            visited.add(node)
        node.clear_cache()
        check_tree(desktop.belongs(node.get_process_id(), pid), 'owner')
        count = node.childCount
        check_tree(type(count) is int and count >= 0, 'inventory')
        check_tree(count < 1600 - len(records), 'nodes')
        if readiness:
            need(time.monotonic() < readiness_deadline, 'goal' if surface == 'goal-detail' else 'company')
            role = node.getRoleName()
            state = node.getState()
            name = desktop.normalize(node.name or '') if role in (*NAMED_REGIONS, 'heading') or company_branch else ''
            company_branch = company_branch or (role in NAMED_REGIONS
                and name in (company_heading(ORIGINAL), company_heading(PEER)))
            text = desktop.get_text(node, writing=True) if role == 'heading' or (company_branch and role in TEXT_CUES) else ''
            row = {
                'role': role, 'name': name, 'text': text,
                'states': {'VISIBLE'} if state.contains(desktop.pyatspi.STATE_VISIBLE) else set(),
            }
        else:
            row = desktop.describe(node, strict=True) if scoped_tree else desktop.describe(node)
        if row['role'] in NAMED_REGIONS and row['name'] in (OPENING_GOAL, GOAL, company_heading(ORIGINAL), company_heading(PEER)):
            if node.getState().contains(desktop.pyatspi.STATE_BUSY):
                row['states'].add('BUSY')
        row.update(path=path, identity=node)
        if not readiness and row['role'] in ENTRIES and row['name'] == 'Your private note':
            if 'EDITABLE' in row['states']:
                row['raw_note'] = raw_note_value(desktop, node)
            targets = []
            for relation in node.getRelationSet():
                if relation.getRelationType() != desktop.pyatspi.RELATION_DESCRIBED_BY:
                    continue
                target_count = relation.getNTargets()
                need(type(target_count) is int and 0 <= target_count <= 2
                     and len(targets) + target_count <= 2, 'control')
                targets.extend(relation.getTarget(index) for index in range(target_count))
            row['note_description_targets'] = targets
            for target in targets:
                check_tree(target is not None, 'node')
                check_tree(desktop.belongs(target.get_process_id(), pid), 'owner')
            row['description'] = ' '.join(
                desktop.get_text(target, writing=True) or desktop.normalize(target.name or '') for target in targets
            )
        if not readiness and row['role'] in SELECTS:
            label = desktop.relations(node, desktop.pyatspi.RELATION_LABELLED_BY, writing=scoped_tree)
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
            except NotImplementedError:
                pass
            except desktop.ACCESS_ERRORS:
                if scoped_tree:
                    raise
        if not readiness and row['role'] in OPTIONS and node.getState().contains(desktop.pyatspi.STATE_SELECTED):
            row['states'].add('SELECTED')
        records.append(row)
        children = inventory(node, count)
        start = len(records)
        for index, child in enumerate(children):
            walk(child, (*path, index), company_branch)
        if not readiness and row['role'] in SELECTS:
            row['selected'].update(option['name'] for option in records[start:]
                                   if option['role'] in OPTIONS and 'SELECTED' in option['states'])
        if not readiness:
            if scoped_tree:
                node.clear_cache()
                check_tree(desktop.belongs(node.get_process_id(), pid), 'owner')
            inventory_unchanged(node, children)

    try:
        display = desktop.pyatspi.Registry.getDesktop(0)
        check_tree(display is not None, 'desktop')
        count = display.childCount
        check_tree(type(count) is int and 0 <= count <= 64, 'desktop')
        children = inventory(display, count)
        roots = [child for child in children if child is not None and desktop.belongs(child.get_process_id(), pid)]
        check_tree(len(roots) == 1, 'roots')
        walk(roots[0], (0,))
        if readiness:
            display.clear_cache()
        inventory_unchanged(display, children)
    except desktop.ACCESS_ERRORS:
        check_tree(False, 'read')
    app.active()
    bound = getattr(app, '_word_draft_company', None)
    if not readiness and bound is not None:
        scope(records, bound, 'company')
    return records


def wait(app, inspect, stage, *, visit=None, surface=None):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        tree = snapshot(app, visit=visit, surface=surface)
        result = inspect(tree)
        need(time.monotonic() < deadline, stage)
        if result is not None:
            return result
        time.sleep(.10)
    raise CheckFailure('company-draft-' + stage)


def evidence(app, heading, stage, *words, visit=None, surface=None):
    def inspect(tree):
        if not isinstance(heading, tuple) and not any(row['role'] == 'heading' and heading in values(row) and 'VISIBLE' in row['states'] for row in tree):
            return None
        branch = scope(tree, heading, stage)
        return branch if all(present(branch, word) for word in words) else None

    return wait(app, inspect, stage, visit=visit, surface=surface)


def keyboard(app):
    import installed_applicant_window as desktop

    app.active()
    focused = desktop.input_command('xdotool', 'getwindowfocus', reason='company-draft-focus').strip()
    need(focused.isdecimal() and int(focused) == int(app.window, 16), 'focus')


def focus(app, heading, label, roles=BUTTONS, *, visit=None, surface=None):
    def lookup(tree):
        if heading and not isinstance(heading, tuple) and not any(row['role'] == 'heading' and heading in values(row)
                               and 'VISIBLE' in row['states'] for row in tree):
            return None
        branch = scope(tree, heading, 'control') if heading else tree
        if not any(row['role'] in roles and row['name'] == label and 'VISIBLE' in row['states'] for row in branch):
            return None
        return scoped_control(tree, heading, label, roles)

    before = wait(app, lookup, 'control', visit=visit, surface=surface)
    deadline = time.monotonic() + 24
    for _ in range(60):
        need(time.monotonic() < deadline, 'focus')
        tree = snapshot(app, visit=visit, surface=surface)
        current = scoped_control(tree, heading, label, roles)
        need(current['identity'] == before['identity'], 'focus')
        if 'FOCUSED' in current['states']:
            if isinstance(heading, tuple):
                need(all(row is current or row['role'] not in BUTTONS + ENTRIES
                         or 'FOCUSED' not in row['states'] for row in tree), 'focus')
            app.visible(current)
            keyboard(app)
            return current, tree
        keyboard(app)
        app.key('Tab')
        time.sleep(.06)
    raise CheckFailure('company-draft-focus')


def press(app, heading, label, *, visit=None, surface=None):
    focus(app, heading, label, visit=visit, surface=surface)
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


def await_destination(app, heading, *, visit, surface):
    stage = 'goal' if surface == 'goal-detail' else 'company'
    deadline = time.monotonic() + 15
    ready_path = None
    while time.monotonic() < deadline:
        tree = destination_tree(app, visit=visit, surface=surface if visit else None, deadline=deadline)
        need(time.monotonic() < deadline, stage)
        pending_goal = stage == 'goal' and any(
            row['role'] in NAMED_REGIONS and row['name'] == OPENING_GOAL and 'VISIBLE' in row['states']
            for row in tree
        )
        expected = OPENING_GOAL if pending_goal else heading
        region = named_region(tree, expected, stage)
        if stage == 'company':
            # The named company pane is retained throughout its native read.
            identity = (region.get('identity'), region['path'])
            need(ready_path is None or ready_path == identity, stage)
            ready_path = identity
            local = [row for row in tree if inside(row, region['path'])]
            need(not present(local, COMPANY_DETAIL_UNAVAILABLE), stage)
            if 'BUSY' not in region['states']:
                need(present(local, ORIGINAL_SOURCE_CONFIRMED), stage)
                return
        elif pending_goal:
            need('BUSY' in region['states'] and not any(
                row['role'] in (*NAMED_REGIONS, 'heading') and heading in values(row)
                and 'VISIBLE' in row['states'] for row in tree
            ), stage)
        elif 'BUSY' not in region['states']:
            # The next operation independently captures and verifies the entire
            # tree. The observation here supplies no control or input authority.
            return
        time.sleep(.10)
    raise CheckFailure('company-draft-' + stage)


def open_company(app, domain, *, visit=None):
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

    shelf_surface = 'followed-companies' if visit else None
    label = wait(app, selected_label, 'company', visit=visit, surface=shelf_surface)
    press(app, 'Followed companies', label, visit=visit, surface=shelf_surface)
    await_destination(app, heading, visit=visit, surface='company-detail')
    evidence(app, heading, 'company', identity_label(domain), ORIGINAL_SOURCE_CONFIRMED,
             visit=visit, surface='company-detail' if visit else None)
    app._word_draft_company = heading
    return heading


def open_goal(app, *, visit):
    press(app, 'Today', f'Open goal, {GOAL}, Most recent goal', visit=visit, surface='today')
    await_destination(app, GOAL, visit=visit, surface='goal-detail')
    press(app, GOAL, 'Followed companies', visit=visit, surface='goal-detail')
    return open_company(app, ORIGINAL, visit=visit)


def note_step(step, action):
    try:
        return action()
    except CheckFailure as error:
        fault = str(error).removeprefix('company-draft-')
        if step not in NOTE_STEPS:
            raise
        if isinstance(error, _UnscopedTreeFailure) and error.invariant in TREE_INVARIANTS:
            fault = f'tree-{error.invariant}'
        elif fault not in NOTE_FAULTS:
            raise
        raise CheckFailure(f'company-draft-private-note-{step}-{fault}') from None


def write_note_text(app, text):
    import installed_applicant_window as desktop

    keyboard(app)
    desktop.input_command('xdotool', 'type', '--clearmodifiers', '--delay', '12', text,
                          reason='company-draft-text')


def checked_note_text(app, panel, field, text):
    current = scoped_control(snapshot(app), panel, 'Your private note', ENTRIES)
    need(current['identity'] == field['identity'] and 'FOCUSED' in current['states'], 'focus')
    app.visible(current)
    keyboard(app)
    need(current.get('raw_note') == text, 'text')


def save_verified_note(app, panel, field, text):
    _, tree = focus(app, panel, 'Save note')
    current = scoped_control(tree, panel, 'Your private note', ENTRIES)
    need(current['identity'] == field['identity'] and current.get('raw_note') == text, 'text')
    app.key('Return')


def private_save(app, company):
    panel = (company, 'Private note')
    note_step('open', lambda: press(app, panel, 'Open private note'))
    note_step('open', lambda: evidence(app, panel, 'control', 'No private note saved.'))
    note_step('add', lambda: press(app, panel, 'Add note'))
    field, _ = note_step('editing', lambda: focus(app, panel, 'Your private note', ENTRIES))
    note_step('editing', lambda: need(field.get('raw_note') == '', 'text'))
    note_step('text-input', lambda: write_note_text(app, NOTE))
    note_step('readback', lambda: checked_note_text(app, panel, field, NOTE))
    note_step('save', lambda: save_verified_note(app, panel, field, NOTE))
    note_step('save', lambda: evidence(app, panel, 'unconfirmed', NOTE, 'Private note saved.'))


def discard_private_edit(app, company):
    try:
        edit_and_discard_note(app, company)
    except CheckFailure as error:
        if str(error) in ('company-draft-control', 'company-draft-focus', 'company-draft-text'):
            raise CheckFailure('company-draft-note') from None
        raise


def edit_and_discard_note(app, company):
    panel = (company, 'Private note')
    press(app, panel, 'Edit note')
    field, _ = focus(app, panel, 'Your private note', ENTRIES)
    need(field.get('raw_note') == NOTE, 'note')
    app.key('ctrl+a')
    current, _ = focus(app, panel, 'Your private note', ENTRIES)
    need(current['identity'] == field['identity'], 'focus')
    need(current.get('raw_note') == NOTE, 'note')
    write_note_text(app, UNSAVED)
    checked_note_text(app, panel, field, UNSAVED)
    press(app, company, 'Prepare an open application')
    evidence(app, panel, 'note', 'Discard your unsaved note changes?')
    press(app, panel, 'Keep editing')
    field, _ = focus(app, panel, 'Your private note', ENTRIES)
    need(field.get('raw_note') == UNSAVED, 'note')
    press(app, panel, 'Cancel')
    press(app, panel, 'Discard changes')
    evidence(app, panel, 'note', NOTE)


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
    company = open_goal(app, visit='writer')
    evidence(app, company, 'company', REASON, visit='writer', surface='private-reason')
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
    company = open_goal(app, visit='reader')
    evidence(app, company, 'company', REASON, visit='reader', surface='private-reason')
    observe(READ_STEPS[0])
    inspect_history(app, company, documents)
    observe(READ_STEPS[1])
    panel = (company, 'Private note')
    press(app, panel, 'Open private note')
    evidence(app, panel, 'note', NOTE)
    observe(READ_STEPS[2])
    press(app, panel, 'Close private note')
    press(app, company, 'Go back to the list')
    app._word_draft_company = None
    peer = open_company(app, PEER)
    evidence(app, peer, 'peer', 'Application channel unknown')
    press(app, peer, 'Saved drafts')
    branch = evidence(app, 'Open application', 'peer', 'No drafts saved for this company and goal.')
    need(not any(present(branch, value) for value in INTRODUCTIONS), 'peer')
    press(app, 'Saved drafts', 'Back to company')
    peer_note = (peer, 'Private note')
    press(app, peer_note, 'Open private note')
    evidence(app, peer_note, 'peer', 'No private note saved.')
    observe(READ_STEPS[3])
