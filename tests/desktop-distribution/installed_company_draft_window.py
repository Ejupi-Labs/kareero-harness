"""Drive the ordinary installed company note and open-application panels."""

from contextlib import contextmanager, nullcontext
from datetime import datetime
import re
import time
from typing import NamedTuple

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
PEER_REFUSALS = frozenset(f'company-draft-peer-{cue}' for cue in (
    'channel', 'history', 'content', 'note',
))
REASONS |= PEER_REFUSALS
DRAFT_SAVE_REFUSALS = frozenset(f'company-draft-save-{condition}' for condition in (
    'before', 'binding', 'pending', 'status', 'result', 'revision',
))
NOTE_STEPS = ('open', 'add', 'editing', 'text-input', 'readback', 'save')
EDIT_REFUSALS = frozenset('company-draft-private-edit-' + action for action in (
    'edit', 'selection', 'replacement', 'leave', 'keep', 'cancel', 'discard', 'original',
))
DEPARTURE_FAULTS = {
    'traversal': ('control', 'identity', 'tree', 'text', 'visibility', 'focus'),
    'decision': ('ownership', 'identity', 'tree', 'visibility', 'focus'),
}
EDIT_REFUSALS |= frozenset(f'company-draft-private-edit-leave-{stage}-{fault}'
                           for stage, faults in DEPARTURE_FAULTS.items() for fault in faults)
NOTE_PRIVACY = 'Only you see this note. Saving it has no effect on searches.'
NOTE_SAVING = 'Saving private note…'
NOTE_SAVED = 'Private note saved.'
NOTE_CONTENT = 'Note content'
NOTE_GROUP_ROLES = ('group', 'grouping', 'panel')
NOTE_STATUSES = ('status', 'status bar')
NOTE_OUTCOMES = frozenset((
    NOTE_SAVED, 'Private note removed.',
    'The private note changed. Read the current note before making another change.',
    'The note could not be saved. Check its length and use plain text.',
    'The change is not confirmed. Check the current note.',
    'The private note is unavailable.',
))
TREE_SURFACES = ('today', 'goal-detail', 'followed-companies', 'company-detail', 'private-reason')
TREE_INVARIANTS = ('desktop', 'roots', 'node', 'owner', 'nodes', 'depth', 'inventory', 'read')
NOTE_FAULTS = ('control', 'focus', 'text', 'unconfirmed')
NOTE_TREE_FAULTS = tuple(f'tree-{invariant}' for invariant in TREE_INVARIANTS)
PASSIVE_NOTE_READ_PHASES = ('desktop-root', 'retained-route', 'adjacent-status', 'retained-busy-heading',
                            'local-status', 'local-note-body')
RETAINED_READ_OPERATIONS = ('cache', 'owner', 'identity', 'role', 'state', 'name', 'heading-text', 'count', 'child')
RETAINED_READ_FAMILIES = ('bridge', 'capability', 'local', 'other')
PASSIVE_NOTE_INVARIANTS = (*TREE_INVARIANTS, 'pinned-object', 'child-count', 'busy-heading', 'pinned-slot',
                           *(f'read-{phase}' for phase in PASSIVE_NOTE_READ_PHASES),
                           *(f'read-retained-route-{operation}-{family}'
                             for operation in RETAINED_READ_OPERATIONS for family in RETAINED_READ_FAMILIES))
PASSIVE_NOTE_FAULTS = tuple(f'passive-tree-{invariant}' for invariant in PASSIVE_NOTE_INVARIANTS)
NOTE_DESCRIPTION_READS = ('first', 'recheck')
NOTE_DESCRIPTION_FAULTS = ('absent', 'singleton', 'duplicate', 'reversed', 'foreign-or-replaced',
                           'text-mismatch', 'local-mismatch', 'unclassified')
NOTE_FORM_FAULTS = (
    'form-inventory', 'form-visibility', 'form-ancestry', 'form-name', 'form-name-object-marker', 'form-targets',
    'field-description', 'field-description-object-marker', 'field-name', 'field-visibility', 'anchor-visibility',
    'label-inventory', 'label-visibility', 'label-text', 'label-text-object-marker', 'label-relation',
    'action-membership', 'action-visibility', 'identity',
)
NOTE_FORM_REASONS = frozenset(f'company-draft-form-{read}-{fault}'
                             for read in NOTE_DESCRIPTION_READS for fault in NOTE_FORM_FAULTS)
NOTE_REFUSALS = (
    frozenset(f'company-draft-private-note-{step}-{fault}'
              for step in NOTE_STEPS for fault in (*NOTE_FAULTS, *NOTE_TREE_FAULTS))
    | frozenset(f'company-draft-private-note-{step}-{fault}' for step in ('add', 'editing')
                for fault in ('company-heading', 'company-caption', 'note-heading', 'employer', 'privacy'))
    | frozenset(f'company-draft-private-note-{step}-focus-{fault}'
                for step in ('add', 'editing') for fault in (
                    'deadline', 'target', 'ancestor', 'rival', 'keyboard-window'))
    | {'company-draft-private-note-add-focus-identity'}
    | frozenset(f'company-draft-private-note-save-slot-{reason}' for reason in (
        'owner', 'state', 'state-before-return', 'state-after-return', 'read', 'missing', 'deadline',
        'form-inventory', 'membership', 'proof',
        'depth', 'ancestry', 'wrapper-role', 'wrapper-name', 'visibility', 'wrapper-state', 'identity', 'context',
        'group-inventory'))
    | frozenset(f'company-draft-private-note-save-slot-wrapper-{role}-{name}'
                for role in ('panel', 'section', 'filler', 'other') for name in ('named', 'unnamed'))
    | frozenset(f'company-draft-private-note-save-slot-state-{phase}-return-{kind}'
                for phase, kinds in (('before', ('ancestor', 'company', 'note', 'group', 'action')),
                                     ('after', ('ancestor', 'company', 'note', 'group', 'successor')))
                for kind in kinds)
    | frozenset(f'company-draft-private-note-save-slot-state-{phase}-return-{boundary}-ancestor-{fault}'
                for phase in ('before', 'after') for boundary in ('outer', 'inner')
                for fault in ('missing', 'defunct', 'collapsed', 'read', 'visibility')
                if boundary == 'inner' or fault != 'visibility')
    | frozenset(f'company-draft-private-note-save-activity-{reason}' for reason in (
        'arm', 'owner', 'state', 'read', 'missing', 'incomplete', 'sequence', 'limit', 'deadline', 'cleanup'))
    | {'company-draft-private-note-editing-description'}  # Previously recorded receipts.
    | frozenset(f'company-draft-private-note-editing-description-{read}-{fault}'
                for read in NOTE_DESCRIPTION_READS for fault in NOTE_DESCRIPTION_FAULTS)
    | frozenset('company-draft-private-note-editing-' + reason.removeprefix('company-draft-')
                for reason in NOTE_FORM_REASONS)
    | frozenset(f'company-draft-private-note-save-result-{fault}' for fault in ('unconfirmed', *NOTE_TREE_FAULTS))
    | frozenset(f'company-draft-private-note-save-result-{fault}' for fault in PASSIVE_NOTE_FAULTS)
)
TREE_REFUSALS = {
    f'company-draft-tree-{visit}-{surface}-{invariant}': launch
    for visit, launch in (('writer', 'writing-window'), ('reader', 'reader-window'))
    for surface in TREE_SURFACES
    for invariant in TREE_INVARIANTS
}
GOAL_READ_OPERATIONS = ('desktop', 'identity', 'cache-owner', 'role-state', 'role', 'state', 'label',
                        'content', 'geometry', 'children', 'inventory', 'unattributed')
TREE_REFUSALS.update({
    f'company-draft-tree-{visit}-goal-detail-{phase}-read-{operation}': launch
    for visit, launch in (('writer', 'writing-window'), ('reader', 'reader-window'))
    for phase in ('settle', 'traverse')
    for operation in GOAL_READ_OPERATIONS
})
NAMED_REGIONS = ('landmark', 'region', 'section')
TEXT_CUES = ('paragraph', 'text', 'static', 'status', 'status bar', 'section-text')
OPENING_GOAL = 'Opening goal'
SHELF_HEADING = 'Followed companies'
SHELF_READY = 'Choose a company to view its saved evidence.'
COMPANY_REGION = 'Saved company details'
NOTE_REGION = 'Private note'
APPLICATION_HEADING = 'Open application'
INTRODUCTION_HEADING = 'Write your introduction'
PREPARING = 'Checking the official invitation and your CVs…'
ORIGINAL_SOURCE_CONFIRMED = 'Original source confirmed.'
COMPANY_DETAIL_UNAVAILABLE = 'The saved company evidence is unavailable.'
BUTTONS = ('push button', 'button')
ENTRIES = ('entry', 'text', 'paragraph')
SELECTS = ('combo box', 'list box')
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


def named_region(tree, heading, stage, *, label=None):
    region = only((row for row in tree if row['role'] in NAMED_REGIONS and row['name'] == (label or heading)
                   and 'VISIBLE' in row['states']), stage)
    anchor = only((row for row in tree if row['role'] == 'heading' and heading in values(row)
                   and 'VISIBLE' in row['states']), stage)
    need(region['path'] != anchor['path'] and inside(anchor, region['path']), stage)
    return region


def scope(tree, heading, stage):
    if isinstance(heading, tuple):
        company, name = heading
        company_branch = scope(tree, company, stage)
        region = named_region(tree, name, stage)
        need(region in company_branch, stage)
        branch = [row for row in company_branch if inside(row, region['path'])]
        if name == NOTE_REGION:
            need(present(branch, company), stage)
        return branch
    if heading in (GOAL, SHELF_HEADING, company_heading(ORIGINAL), company_heading(PEER)):
        label = COMPANY_REGION if heading in (company_heading(ORIGINAL), company_heading(PEER)) else heading
        region = named_region(tree, heading, stage, label=label)
        need('BUSY' not in region['states'], stage)
        return [row for row in tree if inside(row, region['path'])]
    anchor = only((row for row in tree if row['role'] == 'heading' and heading in values(row)
                   and 'VISIBLE' in row['states']), stage)
    return [row for row in tree if inside(row, anchor['path'][:-1])]


def present(tree, value):
    return any(value in values(row) and 'VISIBLE' in row['states'] for row in tree)


def private_note_description_fault(targets, local_values, originals, description, expected_values):
    if targets is None:
        return 'unclassified'
    if len(targets) == 0:
        return 'absent'
    if len(targets) == 1:
        return 'singleton'
    if len(targets) != 2:
        return 'unclassified'
    if targets[0] == targets[1]:
        return 'duplicate'
    pair = tuple(targets)
    if pair == originals[::-1]:
        return 'reversed'
    if pair != originals:
        return 'foreign-or-replaced'
    if description is None:
        return 'unclassified'
    if description != ' '.join(expected_values):
        return 'text-mismatch'
    if local_values is not None and local_values != [{text} for text in expected_values]:
        return 'local-mismatch'
    return 'unclassified'


def note_description_values(branch, targets):
    return [values(row) for target in targets for row in branch
            if row['identity'] == target and 'VISIBLE' in row['states']]


def refuse_note_description(field, branch, expected_values, context):
    if context is None:
        raise CheckFailure('company-draft-control')
    read, originals = context
    targets = field.get('note_description_targets')
    local_values = note_description_values(branch, targets) if targets is not None else None
    fault = private_note_description_fault(targets, local_values, originals, field.get('description'), expected_values)
    raise CheckFailure(f'company-draft-description-{read}-{fault}')


class NoteFormProof(NamedTuple):
    route: str
    controls: tuple
    form_path: tuple
    anchors: tuple


def structural_form_path(branch, note, form, anchors, stage):
    note_path = note['path']
    expected_paths = tuple((*note_path, index) for index in range(3))
    need(tuple(path for _, path in anchors[-3:]) == expected_paths, stage)
    for identity, path in anchors[-3:]:
        anchor = only((row for row in branch if row['path'] == path), stage)
        need(anchor['identity'] == identity and VISIBLE <= anchor['states'], stage)

    slot = (*note_path, 3)
    need(inside(form, slot), stage)
    path = form['path']
    owners = tuple(only((row for row in branch if row['path'] == path[:depth]), stage)
                   for depth in range(len(slot), len(path) + 1))
    need(owners[-1] is form and all(VISIBLE <= row['states'] for row in owners)
         and all(row['role'] in ('section', 'panel', 'group', 'grouping', 'filler')
                 for row in owners[:-1]), stage)
    return tuple(native_binding(row, stage) for row in owners)


def native_note_form(tree, panel, field, branch, expected_values, context):
    read = context[0] if context is not None else None

    def stage(fault):
        return f'form-{read}-{fault}' if read in NOTE_DESCRIPTION_READS else 'control'

    def check_text(row, key, expected, fault):
        value = row.get(key)
        if value == expected:
            return
        # A skipped native read cannot tell us whether the property was wrong.
        if key not in row:
            raise CheckFailure('company-draft-control')
        marker = fault + '-object-marker'
        if (marker in NOTE_FORM_FAULTS and isinstance(value, str) and '\ufffc' in value
                and ' '.join(value.replace('\ufffc', '').split()) == expected):
            fault = marker
        raise CheckFailure('company-draft-' + stage(fault))

    note, _, anchors = private_note_editor_anchors(tree, panel)
    ordered = tuple(identity for identity, _ in anchors[-2:])
    form = only((row for row in branch if row['role'] == 'form' and 'VISIBLE' in row['states']),
                stage('form-inventory'))
    need(VISIBLE <= form['states'], stage('form-visibility'))
    need(form['path'] != field['path'] and inside(field, form['path']), stage('form-ancestry'))
    expected_description = ' '.join(expected_values)
    check_text(form, 'note_form_name', expected_description, 'form-name')
    relation_count = form.get('note_form_relation_count')
    structural = relation_count == 0
    form_path = ()
    if structural:
        form_path = structural_form_path(branch, note, form, anchors, stage('form-ancestry'))
    else:
        need(relation_count == 1 and form.get('note_form_targets') == ordered, stage('form-targets'))
    check_text(field, 'note_native_description', expected_description, 'field-description')
    check_text(field, 'note_native_name', 'Your private note', 'field-name')
    need(VISIBLE <= field['states'], stage('field-visibility'))
    targets = [row for target in ordered for row in branch if row['identity'] == target]
    need(len(targets) == 2 and all(VISIBLE <= row['states'] for row in targets), stage('anchor-visibility'))
    need([values(row) for row in targets] == [{text} for text in expected_values], 'control')
    label = only((row for row in branch if row['role'] == 'label' and 'VISIBLE' in row['states']),
                 stage('label-inventory'))
    need(VISIBLE <= label['states'], stage('label-visibility'))
    need(ENABLED <= label['states'] and inside(label, form['path'])
         and label['path'][:-1] == field['path'][:-1], stage('label-relation'))
    check_text(label, 'note_label_text', 'Your private note', 'label-text')
    need(field.get('note_label_targets') == (label['identity'],), stage('label-relation'))
    try:
        actions = [scoped_control(tree, panel, title) for title in ('Save note', 'Cancel')]
    except CheckFailure:
        raise CheckFailure('company-draft-' + stage('action-membership')) from None
    for action in actions:
        need(VISIBLE <= action['states'], stage('action-visibility'))
        need(inside(action, form['path']), stage('action-membership'))
    bindings = tuple(native_binding(row, stage('identity')) for row in (form, label, field, *actions))
    identities = [identity for identity, _ in (*bindings, *anchors[-2:], *form_path[:-1])]
    need(len(set(identities)) == len(identities)
         and all(sum(row.get('identity') == identity for row in tree) == 1 for identity in identities),
         stage('identity'))
    if structural:
        field['note_form_proof'] = NoteFormProof('structural', bindings, form_path, anchors[-2:])
    else:
        field['note_form_proof'] = NoteFormProof('labelled', bindings, (), ())
        field['note_form_targets'] = form['note_form_targets']


def scoped_control(tree, heading, label, roles=BUTTONS, *, description_context=None):
    branch = scope(tree, heading, 'control') if heading else tree
    selected = only((row for row in branch if row['role'] in roles and row['name'] == label
                     and 'VISIBLE' in row['states']), 'control')
    need(ENABLED <= selected['states'], 'control')
    if isinstance(heading, tuple) and heading[1] == NOTE_REGION and roles == ENTRIES:
        company, _ = heading
        expected_values = (company, NOTE_PRIVACY)
        need('EDITABLE' in selected['states'], 'control')
        # An unnamed peer can share the note label. Never choose by name alone.
        need(all(row is selected or row['role'] not in ENTRIES or
                 not {'VISIBLE', 'EDITABLE'} <= row['states'] for row in branch), 'control')
        if selected.get('note_description_present') is False and 'note_native_description' in selected:
            try:
                native_note_form(tree, heading, selected, branch, expected_values, description_context)
            except CheckFailure as error:
                if error.reason in NOTE_FORM_REASONS:
                    raise
                refuse_note_description(selected, branch, expected_values, description_context)
            return selected
        if selected.get('description') != ' '.join(expected_values):
            refuse_note_description(selected, branch, expected_values, description_context)
        if 'identity' in selected:
            targets = selected.get('note_description_targets', ())
            local_values = note_description_values(branch, targets)
            if not (len(targets) == len(local_values) == 2 and local_values == [{company}, {NOTE_PRIVACY}]):
                refuse_note_description(selected, branch, expected_values, description_context)
    return selected


def option_distance(options, document, current):
    labels = [row['name'] for row in options]
    target = document_label(document)
    need(len(labels) == len(set(labels)) == 3 and labels[0] == 'Choose a CV version'
         and target in labels and current in labels, 'choice')
    return labels.index(target) - labels.index(current)


def history_matches(tree, documents, company=None):
    heading = (company, 'Saved drafts') if company else 'Saved drafts'
    branch = scope(tree, heading, 'history')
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


def destination_tree(app, *, visit, surface, deadline, note_route=None, prepare_route=None):
    if prepare_route is not None:
        return prepare_cues(app, prepare_route, deadline)
    return capture_tree(app, visit=visit, surface=surface, readiness_deadline=deadline, note_route=note_route)


def prepare_cues(app, pinned, deadline):
    import installed_applicant_window as desktop

    app.active()
    need(app.client()[2:] == (960, 700), 'window')
    records = []
    pid = app.process.pid
    stage = 'prepare'
    application = next(path for path, row in pinned.items() if APPLICATION_HEADING in values(row))
    parent = only((path for path, row in pinned.items() if row['role'] in NAMED_REGIONS
                   and row['name'] == APPLICATION_HEADING and application[:len(path)] == path), stage)

    def count(node, limit):
        size = node.childCount
        need(type(size) is int and 0 <= size <= limit, stage)
        return size

    def walk(node, path, status_depth=0):
        need(node is not None and time.monotonic() < deadline and len(records) < 160, stage)
        node.clear_cache()
        need(desktop.belongs(node.get_process_id(), pid), stage)
        original = pinned.get(path)
        if original is not None:
            need(node == original['identity'], stage)
        role = node.getRoleName()
        name = desktop.normalize(node.name or '') if role in (*NAMED_REGIONS, 'heading', *NOTE_STATUSES) else ''
        visible = node.getState().contains(desktop.pyatspi.STATE_VISIBLE)
        text = desktop.get_text(node, writing=True) if visible and (role in ('heading', *NOTE_STATUSES) or status_depth and role in TEXT_CUES) else ''
        records.append(dict(path=path, identity=node, role=role, name=name, text=text,
                            states={'VISIBLE'} if visible else set()))
        route = {target[len(path)] for target in pinned if len(target) > len(path) and target[:len(path)] == path}
        # Read the application children and the ready editor's first heading.
        stage_container = len(path) == len(parent) + 1 and path[:-1] == parent
        if visible and path == parent:
            route.update(range(count(node, 64)))
        elif visible and stage_container and role in NAMED_REGIONS and name == INTRODUCTION_HEADING:
            need(count(node, 64) > 0, stage)
            route.add(0)
        in_status = visible and (role in NOTE_STATUSES or status_depth)
        if in_status and not (name or text) and status_depth < 2:
            route.update(range(count(node, 8)))
        for index in sorted(route):
            walk(node.getChildAtIndex(index), (*path, index), status_depth + 1 if in_status else 0)

    try:
        display = desktop.pyatspi.Registry.getDesktop(0)
        need(display is not None, stage)
        roots = [display.getChildAtIndex(index) for index in range(count(display, 64))]
        need(all(root is not None for root in roots), stage)
        root = only((root for root in roots if desktop.belongs(root.get_process_id(), pid)), stage)
        walk(root, (0,))
    except desktop.ACCESS_ERRORS:
        raise CheckFailure('company-draft-prepare') from None
    app.active()
    need(time.monotonic() < deadline, stage)
    return records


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


@contextmanager
def exact_inventory(app):
    previous = getattr(app, '_word_draft_exact_inventory', False) is True
    app._word_draft_exact_inventory = True
    try:
        yield
    finally:
        app._word_draft_exact_inventory = previous


def private_note_owns_relations(row):
    return row['role'] == 'form' or (row['role'] in ENTRIES and (
        row['name'] == 'Your private note' or not row['name'] and 'EDITABLE' in row['states']))


def capture_tree(app, *, visit, surface, readiness_deadline=None, note_route=None):
    import installed_applicant_window as desktop

    readiness = readiness_deadline is not None
    save_observation = note_route is not None
    saved_text = getattr(app, '_word_draft_note_result', None)
    save_inventory = not readiness and isinstance(saved_text, str)
    retained = note_route
    if save_inventory:
        retained = getattr(app, '_word_draft_note_readback', None)
    scoped_tree = visit is not None or surface is not None and not readiness
    strict_inventory = scoped_tree or not readiness and getattr(app, '_word_draft_exact_inventory', False) is True
    need(not scoped_tree or (visit in ('writer', 'reader') and surface in TREE_SURFACES), 'tree')

    def check_tree(condition, invariant):
        if condition:
            return
        if scoped_tree:
            raise CheckFailure(f'company-draft-tree-{visit}-{surface}-{invariant}')
        raise _UnscopedTreeFailure(invariant) from None

    read_phase = 'desktop-root'
    goal_detail = scoped_tree and surface == 'goal-detail' and not save_observation
    goal_operation = 'unattributed'

    def observe_read(operation):
        nonlocal goal_operation
        goal_operation = operation

    def goal_tree_failure():
        phase = 'settle' if readiness else 'traverse'
        check_tree(False, f'{phase}-read-{goal_operation}')

    def check_window(read):
        if not goal_detail:
            return read()
        observe_read('desktop')
        try:
            return read()
        except desktop.ACCESS_ERRORS:
            goal_tree_failure()

    def retained_read(operation, read):
        if goal_detail:
            observe_read({
                'count': 'children', 'identity': 'identity', 'cache': 'cache-owner', 'owner': 'cache-owner',
                'role': 'role', 'state': 'state', 'name': 'label', 'heading-text': 'content',
            }.get(operation, 'unattributed'))
        if not save_observation or read_phase != 'retained-route':
            return read()
        try:
            return read()
        except desktop.ACCESS_ERRORS as error:
            bridge_error = getattr(getattr(desktop, 'GLib', None), 'Error', ())
            if isinstance(error, bridge_error):
                family = 'bridge'
            elif isinstance(error, NotImplementedError):
                family = 'capability'
            elif isinstance(error, (RuntimeError, AttributeError, ValueError)):
                family = 'local'
            else:
                family = 'other'
            check_tree(False, f'read-retained-route-{operation}-{family}')

    check_window(app.active)
    need(check_window(app.client)[2:] == (960, 700), 'window')
    records = []
    pid = app.process.pid

    visited = set()

    def inventory(node, count, operation='children'):
        observe_read(operation)
        children = [node.getChildAtIndex(index) for index in range(count)]
        if strict_inventory:
            check_tree(all(child is not None for child in children), 'node')
            observe_read('identity' if operation == 'children' else operation)
            check_tree(len(set(children)) == count, 'inventory')
        return children

    def inventory_unchanged(node, children):
        observe_read('inventory')
        check_tree(node.childCount == len(children), 'inventory')
        if strict_inventory:
            check_tree(inventory(node, len(children), 'inventory') == children, 'inventory')

    def required_child_count(node, remaining):
        count = retained_read('count', lambda: node.childCount)
        check_tree(type(count) is int and count >= 0, 'child-count' if save_observation else 'inventory')
        check_tree(count < remaining, 'nodes')
        return count

    def native_string(value):
        return desktop.normalize(value) if isinstance(value, str) else ''

    def relation_targets(relation, limit):
        count = relation.getNTargets()
        need(type(count) is int and 0 <= count <= limit, 'control')
        targets = tuple(relation.getTarget(index) for index in range(count))
        for target in targets:
            check_tree(target is not None, 'node')
            check_tree(desktop.belongs(target.get_process_id(), pid), 'owner')
        return targets

    def relations_of(node):
        relations = node.getRelationSet()
        need(isinstance(relations, (list, tuple)), 'control')
        native = [(relation, relation.getRelationType()) for relation in relations]
        need(all(isinstance(kind, int) and not isinstance(kind, bool) and kind > 0
                 for _, kind in native), 'control')
        return native

    def matching_relations(relations, kind):
        need(kind is not None, 'control')
        return [relation for relation, observed in relations if observed == kind]

    def read_note_forms():
        labelled = getattr(desktop.pyatspi, 'RELATION_LABELLED_BY', None)
        for field in records:
            if field.get('note_description_present') is not False or not field.get('note_native_description'):
                continue
            notes = [row for row in records if row['role'] in NAMED_REGIONS and row['name'] == NOTE_REGION
                     and inside(field, row['path'])]
            if len(notes) != 1:
                continue
            forms = [row for row in records if row['role'] == 'form' and 'VISIBLE' in row['states']
                     and inside(row, notes[0]['path'])]
            if len(forms) != 1 or not inside(field, forms[0]['path']):
                continue
            form = forms[0]
            node = form['identity']
            form['note_form_name'] = native_string(node.name)
            relations = matching_relations(relations_of(node), labelled)
            form['note_form_relation_count'] = len(relations)
            if len(relations) == 1:
                form['note_form_targets'] = relation_targets(relations[0], 2)
            for label in records:
                if label['role'] == 'label' and VISIBLE <= label['states'] and inside(label, form['path']):
                    label['note_label_text'] = desktop.get_text(label['identity'], writing=True)

    def refuse_retired(node):
        if retained is not None and retained.replacement is not None:
            invariant = 'pinned-object' if save_observation else 'inventory'
            check_tree(node != retained.form_route[-1][0], invariant)

    def walk(node, path, reading_region=False, in_note=False, *, busy_heading=False, status_content=False):
        nonlocal read_phase
        local_phase = 'retained-route'
        if save_observation:
            if busy_heading:
                local_phase = 'retained-busy-heading'
            elif status_content or reading_region and not in_note:
                local_phase = 'local-status'
            elif in_note and path not in note_route.pinned:
                local_phase = 'local-note-body'
        read_phase = local_phase
        observe_read('identity')
        check_tree(node is not None, 'node')
        refuse_retired(node)
        remaining = 1600 - len(records)
        check_tree(remaining > 0, 'nodes')
        check_tree(len(path) <= 48, 'depth')
        if strict_inventory:
            check_tree(node not in visited, 'inventory')
            visited.add(node)
        if retained is not None and path in retained.pinned:
            invariant = 'pinned-object' if save_observation else 'inventory'
            check_tree(retained_read('identity', lambda: node == retained.pinned[path]), invariant)
        retained_read('cache', lambda: node.clear_cache())
        check_tree(retained_read('owner', lambda: desktop.belongs(node.get_process_id(), pid)), 'owner')
        if not save_observation:
            count = required_child_count(node, remaining)
        if readiness:
            stage = 'unconfirmed' if save_observation else 'goal' if surface == 'goal-detail' else 'company'
            need(time.monotonic() < readiness_deadline, stage)
            role = retained_read('role', lambda: node.getRoleName())
            if save_observation and role in NOTE_STATUSES and (reading_region or path == note_route.progress):
                local_phase = read_phase = 'local-status'
            state = retained_read('state', lambda: node.getState())
            name = (retained_read('name', lambda: desktop.normalize(node.name or ''))
                    if role in (*NAMED_REGIONS, 'heading') or reading_region else '')
            destination = role in NAMED_REGIONS and name in (OPENING_GOAL, GOAL, SHELF_HEADING, COMPANY_REGION, NOTE_REGION)
            busy = destination and retained_read('state', lambda: state.contains(desktop.pyatspi.STATE_BUSY))
            reading_region = (path == note_route.note[1] or reading_region) if save_observation else (
                reading_region or destination and not busy)
            text = ''
            if role == 'heading':
                text = retained_read('heading-text', lambda: desktop.get_text(node, writing=True))
            elif reading_region and role in TEXT_CUES:
                text = retained_read('heading-text', lambda: desktop.get_text(node, writing=True)) if goal_detail else desktop.get_text(node, writing=True)
            visible = retained_read('state', lambda: state.contains(desktop.pyatspi.STATE_VISIBLE))
            row = {'role': role, 'name': name, 'text': text, 'states': {'VISIBLE'} if visible else set()}
            if surface == 'company-refresh' and role == 'heading' and state.contains(desktop.pyatspi.STATE_FOCUSED):
                row['states'].add('FOCUSED')
            if busy:
                row['states'].add('BUSY')
            if save_observation and role in NOTE_GROUP_ROLES and name == NOTE_CONTENT:
                row['observed_name'] = name
                row['states'].update(flag for flag in ('SHOWING', 'EDITABLE', 'FOCUSABLE', 'FOCUSED', 'DEFUNCT', 'COLLAPSED')
                                     if (native := getattr(desktop.pyatspi, 'STATE_' + flag, None)) is not None
                                     and retained_read('state', lambda: state.contains(native)))
            if save_observation and role in BUTTONS:
                row['states'].update(flag for flag in ('ENABLED', 'SENSITIVE')
                                     if retained_read('state', lambda: state.contains(
                                         getattr(desktop.pyatspi, 'STATE_' + flag))))
        else:
            if goal_detail:
                observe_read('unattributed')
                row = desktop.describe(node, strict=True, observe_read=observe_read)
            elif in_note:
                row = desktop.describe(node, strict=strict_inventory or save_inventory,
                                       defer_relations_for=private_note_owns_relations)
            else:
                row = desktop.describe(node, strict=True) if scoped_tree or save_inventory else desktop.describe(node)
            if row['role'] in NAMED_REGIONS and row['name'] in (OPENING_GOAL, GOAL, SHELF_HEADING, COMPANY_REGION, NOTE_REGION):
                observe_read('state')
                if node.getState().contains(desktop.pyatspi.STATE_BUSY):
                    row['states'].add('BUSY')
        observe_read('unattributed')
        row.update(path=path, identity=node)
        if save_observation:
            in_note = inside(row, note_route.note[1])
        elif not readiness and row['role'] in NAMED_REGIONS and row['name'] == NOTE_REGION:
            in_note = True
        if save_observation and in_note and role in ENTRIES and name == 'Your private note':
            if retained_read('state', lambda: state.contains(desktop.pyatspi.STATE_EDITABLE)):
                row['states'].add('EDITABLE')
                row['raw_note'] = raw_note_value(desktop, node)
        expected_note = note_route.text if save_observation else saved_text
        if ((save_observation or save_inventory) and in_note and row['role'] in TEXT_CUES
                and row['role'] not in NOTE_STATUSES and desktop.normalize(expected_note) in values(row)):
            row['raw_note'] = raw_note_value(desktop, node)
        elif (strict_inventory and not readiness and not save_inventory and not save_observation
              and in_note and row['role'] in TEXT_CUES and row['role'] not in NOTE_STATUSES
              and 'EDITABLE' not in row['states'] and row['name'] != 'Your private note'
              and NOTE in values(row)):
            # Use this same native inventory. Keep editor relation capture enabled.
            row['raw_note'] = raw_note_value(desktop, node)
        if not readiness and in_note and row['role'] in ENTRIES and row['name'] == 'Your private note':
            if 'EDITABLE' in row['states']:
                row['raw_note'] = raw_note_value(desktop, node)
            relations = relations_of(node)
            descriptions = matching_relations(relations, getattr(desktop.pyatspi, 'RELATION_DESCRIBED_BY', None))
            need(len(descriptions) <= 1, 'control')
            targets = relation_targets(descriptions[0], 2) if descriptions else ()
            present = bool(descriptions)
            row['note_description_present'] = present
            row['note_description_targets'] = list(targets)
            if in_note and not save_inventory:
                row['note_native_description'] = native_string(node.description)
                if not present:
                    labels = matching_relations(relations, getattr(desktop.pyatspi, 'RELATION_LABELLED_BY', None))
                    row['note_native_name'] = native_string(node.name)
                    if len(labels) == 1:
                        row['note_label_targets'] = relation_targets(labels[0], 1)
            row['description'] = ' '.join(
                desktop.get_text(target, writing=True) or desktop.normalize(target.name or '') for target in targets
            )
        if (not readiness and row['role'] in ENTRIES and row['name'] == 'Your introduction'
                and 'EDITABLE' in row['states']):
            row['raw_introduction'] = raw_note_value(desktop, node)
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
                if scoped_tree or row['role'] == 'list box':
                    raise
        if not readiness and row['role'] in OPTIONS:
            if not row['name']:
                row['name'] = row['text']
            observe_read('state')
            if node.getState().contains(desktop.pyatspi.STATE_SELECTED):
                row['states'].add('SELECTED')
        records.append(row)
        if readiness and (
            busy and name in (SHELF_HEADING, COMPANY_REGION, NOTE_REGION)
            or surface == 'company-refresh' and destination and name == COMPANY_REGION
        ):
            # These surfaces keep their heading as the first child. A local
            # company refresh can replace the body without exposing BUSY.
            # Leave that body for the final full inventory.
            heading_path = (*path, 0)
            if save_observation and path == note_route.note[1]:
                check_tree(heading_path in note_route.pinned, 'pinned-slot')
            else:
                if save_observation:
                    count = required_child_count(node, remaining)
                check_tree(count > 0, 'node')
            if save_observation:
                read_phase = 'retained-busy-heading'
            child = node.getChildAtIndex(0)
            check_tree(child is not None, 'node')
            refuse_retired(child)
            check_tree(desktop.belongs(child.get_process_id(), pid), 'owner')
            check_tree(child.getRoleName() == 'heading', 'busy-heading' if save_observation else 'inventory')
            walk(child, heading_path, True, in_note, busy_heading=True)
            return
        if save_observation and role in (*BUTTONS, *ENTRIES, *OPTIONS, *SELECTS, 'heading', 'static'):
            return
        if save_observation:
            if reading_region and path == note_route.note[1]:
                local_phase = read_phase = 'local-note-body'
            count = required_child_count(node, remaining)
        if save_observation and not reading_region:
            positions = {target[len(path)] for target in note_route.pinned
                         if len(target) > len(path) and target[:len(path)] == path}
            check_tree(all(index < count for index in positions), 'pinned-slot')
            # Only note-related live regions are relevant beside the pinned route.
            status_parent = path in (note_route.company[1], note_route.progress[:-1])
            for index in range(count) if status_parent else sorted(positions):
                read_phase = 'retained-route' if index in positions else 'adjacent-status'
                child = retained_read('child', lambda: node.getChildAtIndex(index))
                check_tree(child is not None, 'node')
                refuse_retired(child)
                if index in positions or child.getRoleName() in NOTE_STATUSES:
                    walk(child, (*path, index), index not in positions or (*path, index) == note_route.progress)
            return
        if readiness and role in (*BUTTONS, *ENTRIES, *OPTIONS, *SELECTS, 'heading', 'static'):
            return
        children = inventory(node, count)
        start = len(records)
        for index, child in enumerate(children):
            walk(child, (*path, index), reading_region, in_note, status_content=local_phase == 'local-status')
        if not readiness and row['role'] in SELECTS:
            row['selected'].update(option['name'] for option in records[start:]
                                   if option['role'] in OPTIONS and 'SELECTED' in option['states'])
        if not readiness:
            observe_read('inventory')
            if strict_inventory:
                node.clear_cache()
                check_tree(desktop.belongs(node.get_process_id(), pid), 'owner')
            inventory_unchanged(node, children)

    try:
        observe_read('desktop')
        display = desktop.pyatspi.Registry.getDesktop(0)
        check_tree(display is not None, 'desktop')
        count = display.childCount
        check_tree(type(count) is int and 0 <= count <= 64, 'desktop')
        children = inventory(display, count)
        observe_read('cache-owner')
        roots = [child for child in children if child is not None and desktop.belongs(child.get_process_id(), pid)]
        check_tree(len(roots) == 1, 'roots')
        walk(roots[0], (0,))
        if not readiness and not save_inventory:
            observe_read('unattributed')
            read_note_forms()
        if not save_observation:
            observe_read('inventory')
            if readiness:
                display.clear_cache()
            inventory_unchanged(display, children)
    except desktop.ACCESS_ERRORS:
        if goal_detail:
            goal_tree_failure()
        check_tree(False, f'read-{read_phase}' if save_observation else 'read')
    check_window(app.active)
    bound = getattr(app, '_word_draft_company', None)
    if not readiness and not save_inventory and bound is not None:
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


def keyboard(app, *, stage='focus'):
    import installed_applicant_window as desktop

    app.active()
    focused = desktop.input_command('xdotool', 'getwindowfocus', reason='company-draft-' + stage).strip()
    need(focused.isdecimal() and int(focused) == int(app.window, 16), stage)


NOTE_FOCUS_CONTAINERS = ('application', 'frame', 'document', 'document frame', 'document web', 'scroll pane')


def require_note_focus(tree, control):
    owners = [row for row in tree if 'FOCUSED' in row['states']]
    target_focused = control is not None and any(row is control for row in owners)
    rivals = [row for row in owners if row is not control]
    if rivals:
        path = control.get('path') if target_focused and VISIBLE <= control['states'] else None
        need(type(path) is tuple and all(
            row['role'] not in BUTTONS + ENTRIES + SELECTS and 'EDITABLE' not in row['states']
            and type(row.get('path')) is tuple and len(row['path']) < len(path)
            and path[:len(row['path'])] == row['path']
            for row in rivals
        ), 'focus-rival')
        need(path[:1] == (0,) and ENABLED <= control['states']
             and all(row['path'] and row['role'] in NOTE_FOCUS_CONTAINERS for row in rivals),
             'focus-ancestor')
        # All rows, including unfocused ones, must give one native identity
        # and one inventory slot at each prefix from the application to the control.
        for depth in range(1, len(path) + 1):
            component = only((row for row in tree if row.get('path') == path[:depth]), 'focus-ancestor')
            identity = component.get('identity')
            need(identity is not None and sum(row.get('identity') == identity for row in tree) == 1,
                 'focus-ancestor')
            if depth == 1:
                need(component['role'] == 'application', 'focus-ancestor')
    if control is not None:
        need(target_focused and 'SHOWING' in control['states'], 'focus-target')


def focus(app, heading, label, roles=BUTTONS, *, visit=None, surface=None, inspect_tree=None):
    note_add = label == 'Add note' and isinstance(heading, tuple) and heading[1] == NOTE_REGION

    def lookup(tree):
        if inspect_tree is not None:
            inspect_tree(tree)
        if note_add:
            private_note_editor_anchors(tree, heading)
        if heading and not isinstance(heading, tuple) and not any(row['role'] == 'heading' and heading in values(row)
                               and 'VISIBLE' in row['states'] for row in tree):
            return None
        branch = scope(tree, heading, 'control') if heading else tree
        if not any(row['role'] in roles and row['name'] == label and 'VISIBLE' in row['states'] for row in branch):
            return None
        return scoped_control(tree, heading, label, roles)

    before = wait(app, lookup, 'control', visit=visit, surface=surface)
    deadline_fault = 'focus-deadline' if note_add else 'focus'
    identity_fault = 'focus-identity' if note_add else 'focus'
    window_fault = 'focus-keyboard-window' if note_add else 'focus'
    deadline = time.monotonic() + 24
    for _ in range(60):
        need(time.monotonic() < deadline, deadline_fault)
        tree = snapshot(app, visit=visit, surface=surface)
        if inspect_tree is not None:
            inspect_tree(tree)
        if note_add:
            private_note_editor_anchors(tree, heading)
        current = scoped_control(tree, heading, label, roles)
        need(current['identity'] == before['identity'], identity_fault)
        if 'FOCUSED' in current['states']:
            if note_add:
                require_note_focus(tree, current)
            elif isinstance(heading, tuple):
                need(all(row is current or row['role'] not in BUTTONS + ENTRIES
                         or 'FOCUSED' not in row['states'] for row in tree), 'focus')
            app.visible(current)
            keyboard(app, stage=window_fault)
            return current, tree
        if note_add:
            owners = [row for row in tree if 'FOCUSED' in row['states']]
            need(len(owners) <= 1 and all(row['role'] not in NOTE_FOCUS_CONTAINERS for row in owners),
                 'focus-rival')
        keyboard(app, stage=window_fault)
        app.key('Tab')
        time.sleep(.06)
    raise CheckFailure('company-draft-' + deadline_fault)


def press(app, heading, label, *, visit=None, surface=None, inspect_tree=None, before_return=None):
    if inspect_tree is None:
        focus(app, heading, label, visit=visit, surface=surface)
    else:
        focus(app, heading, label, visit=visit, surface=surface, inspect_tree=inspect_tree)
    if before_return is not None:
        before_return()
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


def shelf_siblings(tree, region):
    path = region['path']
    siblings = sorted((row for row in tree if row['path'][:-1] == path[:-1]), key=lambda row: row['path'])
    return tuple((row.get('identity'), row['path'][-1]) for row in siblings)


def await_destination(app, heading, *, visit, surface, deadline=None, opener=None, verify_tree=None):
    stage = 'goal' if surface == 'goal-detail' else 'control' if surface == 'private-note' else 'company'
    if deadline is None:
        deadline = time.monotonic() + 15
    ready_path = None
    prior_siblings = None
    prior_parent = None
    while time.monotonic() < deadline:
        tree = destination_tree(app, visit=visit, surface=surface, deadline=deadline)
        need(time.monotonic() < deadline, stage)
        if verify_tree is not None:
            verify_tree(tree)
        pending_goal = stage == 'goal' and any(
            row['role'] in NAMED_REGIONS and row['name'] == OPENING_GOAL and 'VISIBLE' in row['states']
            for row in tree
        )
        expected = OPENING_GOAL if pending_goal else heading
        if surface == 'private-note':
            company = named_region(tree, heading[0], stage, label=COMPANY_REGION)
            need('BUSY' not in company['states'], stage)
            local = [row for row in tree if inside(row, company['path'])]
            region = named_region(local, NOTE_REGION, stage)
        else:
            label = COMPANY_REGION if surface == 'company-detail' else None
            region = named_region(tree, expected, stage, label=label)
        if stage != 'goal':
            identity = (region.get('identity'), region['path'])
            if surface == 'followed-companies':
                siblings = shelf_siblings(tree, region)
                parent = next((row.get('identity') for row in tree if row['path'] == region['path'][:-1]), None)
                if ready_path is not None and identity != ready_path:
                    old_path = ready_path[1]
                    previous_index = old_path[-1] - 1
                    need(opener is not None and 'BUSY' not in region['states']
                         and identity[0] is not None and identity[0] == ready_path[0]
                         and identity[1] == (*old_path[:-1], previous_index)
                         and parent is not None and parent == prior_parent
                         and prior_siblings is not None and (opener[0], previous_index) in prior_siblings
                         and all(row.get('identity') not in opener for row in tree), stage)
                    expected = tuple((obj, index - (index > previous_index))
                                     for obj, index in prior_siblings if index != previous_index)
                    need(expected == siblings, stage)
                elif prior_siblings is not None:
                    need(prior_siblings == siblings, stage)
                if (ready_path is None and opener is not None and 'BUSY' in region['states']
                        and any(obj == opener[0] for obj, _ in siblings)):
                    previous = (*identity[1][:-1], identity[1][-1] - 1)
                    need((opener[0], previous[-1]) in siblings and any(
                        row.get('identity') == opener[1] and inside(row, previous) for row in tree
                    ), stage)
                prior_siblings, prior_parent = siblings, parent
            else:
                need(ready_path is None or ready_path == identity, stage)
            ready_path = identity
        local = [row for row in tree if inside(row, region['path'])]
        if surface == 'followed-companies':
            need(not any(present(local, text) for text in (
                'Saved company records are unavailable.', 'Followed companies are unavailable for this goal.',
                'You can follow a company for this goal.', 'No followed companies for this goal.',
            )), stage)
            if 'BUSY' not in region['states']:
                need(present(local, GOAL) and present(local, SHELF_READY)
                     and (opener is None or all(row.get('identity') not in opener for row in tree)), stage)
                return ready_path
        elif surface == 'company-detail':
            need(not present(local, COMPANY_DETAIL_UNAVAILABLE), stage)
            if 'BUSY' not in region['states']:
                need(present(local, ORIGINAL_SOURCE_CONFIRMED), stage)
                return ready_path
        elif surface == 'private-note':
            need(not present(local, 'The private note is unavailable.'), stage)
            if 'BUSY' not in region['states']:
                return ready_path
        elif pending_goal:
            need('BUSY' in region['states'] and not any(
                row['role'] in (*NAMED_REGIONS, 'heading') and heading in values(row)
                and 'VISIBLE' in row['states'] for row in tree
            ), stage)
        elif 'BUSY' not in region['states']:
            return
        time.sleep(.10)
    raise CheckFailure('company-draft-' + stage)


def open_company(app, domain, *, visit=None, opener=None, mark=None):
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

    if mark is not None:
        mark('namesakes')
    shelf_surface = 'followed-companies' if visit else None
    deadline = time.monotonic() + 15
    shelf_anchor = await_destination(app, SHELF_HEADING, visit=visit, surface='followed-companies',
                                     deadline=deadline, opener=opener)
    tree = snapshot(app, visit=visit, surface=shelf_surface)
    shelf = named_region(tree, SHELF_HEADING, 'company')
    need((shelf.get('identity'), shelf['path']) == shelf_anchor
         and present(scope(tree, SHELF_HEADING, 'company'), SHELF_READY), 'company')
    label = selected_label(tree)
    need(label is not None and time.monotonic() < deadline, 'company')
    if mark is not None:
        mark('original-select')
    press(app, 'Followed companies', label, visit=visit, surface=shelf_surface)
    if mark is not None:
        mark('company-source')
    deadline = time.monotonic() + 15
    anchor = await_destination(app, heading, visit=visit, surface='company-detail', deadline=deadline)
    tree = snapshot(app, visit=visit, surface='company-detail' if visit else None)
    region = named_region(tree, heading, 'company', label=COMPANY_REGION)
    branch = scope(tree, heading, 'company')
    need(time.monotonic() < deadline and (region.get('identity'), region['path']) == anchor
         and present(branch, identity_label(domain)) and present(branch, ORIGINAL_SOURCE_CONFIRMED), 'company')
    app._word_draft_company = heading
    return heading


def open_goal(app, *, visit, mark=None):
    if mark is None:
        press(app, 'Today', f'Open goal, {GOAL}, Most recent goal', visit=visit, surface='today')
    else:
        mark('document')
        press(app, 'Today', f'Open goal, {GOAL}, Most recent goal', visit=visit, surface='today',
              inspect_tree=lambda _tree: mark('open-goal'))
        mark('goal-heading')
    await_destination(app, GOAL, visit=visit, surface='goal-detail')
    if mark is not None:
        mark('followed-companies-focus')
    control, tree = focus(app, GOAL, 'Followed companies', visit=visit, surface='goal-detail')
    original = named_region(tree, GOAL, 'goal')
    opener = (original.get('identity'), control.get('identity'))
    need(all(item is not None for item in opener) and opener[0] != opener[1], 'goal')
    if mark is not None:
        mark('followed-companies-activate')
    app.key('Return')
    if mark is None:
        return open_company(app, ORIGINAL, visit=visit, opener=opener)
    return open_company(app, ORIGINAL, visit=visit, opener=opener, mark=mark)


def note_step(step, action):
    try:
        return action()
    except CheckFailure as error:
        fault = str(error).removeprefix('company-draft-')
        if isinstance(error, _UnscopedTreeFailure) and error.invariant in TREE_INVARIANTS:
            fault = f'tree-{error.invariant}'
        reason = f'company-draft-private-note-{step}-{fault}'
        if reason not in NOTE_REFUSALS:
            raise
        raise CheckFailure(reason) from None


def write_note_text(app, text):
    import installed_applicant_window as desktop

    keyboard(app)
    desktop.input_command('xdotool', 'type', '--clearmodifiers', '--delay', '12', text,
                          reason='company-draft-text')


def checked_note_text(app, panel, field, text):
    with exact_inventory(app):
        tree = snapshot(app)
    current = scoped_control(tree, panel, 'Your private note', ENTRIES)
    need(current['identity'] == field['identity'] and 'FOCUSED' in current['states'], 'focus')
    verify_editor_proof(tree, panel, current, field)
    if 'note_editor_proof' in field:
        require_bound_note_focus(tree, current)
    app.visible(current)
    keyboard(app)
    need(current.get('raw_note') == text, 'text')


def native_binding(row, stage):
    need(row.get('identity') is not None, stage)
    return row['identity'], row['path']


def note_binding(tree, panel, stage):
    company = named_region(tree, panel[0], stage, label=COMPANY_REGION)
    need('BUSY' not in company['states'], stage)
    company_rows = [row for row in tree if inside(row, company['path'])]
    note = named_region(company_rows, NOTE_REGION, stage)
    need(sum(row['role'] in NAMED_REGIONS and row['name'] == NOTE_REGION and 'VISIBLE' in row['states']
             for row in tree) == 1, stage)
    return company, note


class NoteSaveRoute(NamedTuple):
    company: tuple
    note: tuple
    editor: tuple
    pinned: dict
    progress: tuple
    description_paths: tuple
    text: str
    form_route: tuple = ()
    replacement: tuple | None = None
    content: tuple | None = None
    inputs: tuple = ()
    content_role: str | None = None


def note_save_route(tree, panel, current, text):
    context = 'slot-context'
    company, note = note_binding(tree, panel, context)
    need('BUSY' not in note['states'], context)
    heading = only((row for row in tree if row['role'] == 'heading' and panel[0] in values(row)
                    and 'VISIBLE' in row['states']), context)
    note_heading_path = (*note['path'], 0)
    note_heading = only((row for row in tree if row['path'] == note_heading_path and row['role'] == 'heading'
                         and NOTE_REGION in values(row) and 'VISIBLE' in row['states']), context)
    progress = (*note['path'][:-1], note['path'][-1] + 1)
    pinned = {row['path']: native_binding(row, 'slot-identity')[0] for row in tree
              if inside(note_heading, row['path']) or inside(heading, row['path'])
              or row['path'] == progress and row['role'] in NOTE_STATUSES}
    branch = [row for row in tree if inside(row, note['path'])]
    form = only((row for row in branch if row['role'] == 'form' and 'VISIBLE' in row['states']),
                'slot-form-inventory')
    try:
        actions = [scoped_control(tree, panel, label) for label in ('Save note', 'Cancel')]
    except CheckFailure as failure:
        if str(failure) != 'company-draft-control':
            raise
        raise CheckFailure('company-draft-slot-membership') from None
    need(all(inside(row, form['path']) and row['path'] != form['path'] for row in (current, *actions)), 'slot-membership')
    proof = current.get('note_form_proof')
    if proof is not None:
        need(native_binding(form, 'slot-identity') == proof.controls[0], 'slot-proof')
    form_path = form['path']
    depth = len(form_path) - len(note['path'])
    need(1 <= depth <= 2, 'slot-depth')
    need(VISIBLE <= form['states'], 'slot-visibility')
    owners = tuple(only((row for row in tree if row['path'] == form_path[:length]), 'slot-ancestry')
                   for length in range(1, len(form_path)))
    named_groups = [row for row in branch if row.get('observed_name') == NOTE_CONTENT
                    or row['name'] == NOTE_CONTENT]
    need(len(named_groups) <= 1, 'slot-group-inventory')
    if depth != 2:
        need(not named_groups, 'slot-membership')
        need(False, 'slot-group-inventory')
    parent = owners[-1]
    # Only the name already read from the form's own parent can identify this group.
    named = parent.get('observed_name') == NOTE_CONTENT and parent['name'] == NOTE_CONTENT
    role = parent['role']
    if role not in NOTE_GROUP_ROLES:
        category = role if role in ('panel', 'section', 'filler') else 'other'
        match = 'named' if named else 'unnamed'
        need(False, f'slot-wrapper-{category}-{match}')
    need(named, 'slot-wrapper-name')
    need(named_groups == [parent], 'slot-group-inventory')
    need(VISIBLE <= parent['states'], 'slot-visibility')
    need(not {'EDITABLE', 'FOCUSABLE', 'FOCUSED', 'DEFUNCT', 'COLLAPSED'} & parent['states'], 'slot-wrapper-state')
    form_route = tuple(native_binding(row, 'slot-identity') for row in (*owners, form))
    need(len({identity for identity, _ in form_route}) == len(form_route), 'slot-identity')
    pinned.update({path: identity for identity, path in form_route[:-1]})
    structural_anchors = note_structural_anchors(current)
    if structural_anchors:
        description_paths = tuple(path for _, path in structural_anchors)
    else:
        targets = note_editor_targets(current)
        description_paths = tuple(row['path'] for row in tree if row.get('identity') in targets)
    need(len(description_paths) == 2, context)
    for path in description_paths:
        description = only((row for row in branch if row['path'] == path), context)
        pinned[path] = native_binding(description, 'slot-identity')[0]
    inputs = []
    for path in (*description_paths, *(row['path'] for row in (current, *actions))):
        for length in range(len(note['path']) + 1, len(path) + 1):
            bound = only((row for row in branch if row['path'] == path[:length]), 'slot-ancestry')
            item = native_binding(bound, 'slot-identity')
            if item not in inputs:
                inputs.append(item)
    return NoteSaveRoute(native_binding(company, 'slot-identity'), native_binding(note, 'slot-identity'),
                         native_binding(current, 'slot-identity'), pinned, progress, description_paths, text,
                         form_route, content=native_binding(parent, 'slot-identity'),
                         inputs=tuple(inputs), content_role=role)


def activate_note_save(app, binding, save, deadline):
    """Use only the retained parents' indexed child references to detect settlement."""
    import installed_applicant_window as desktop

    api = desktop.pyatspi
    pid = app.process.pid
    need(len(binding.form_route) >= 2, 'slot-missing')
    owners, form = binding.form_route[:-1], binding.form_route[-1]
    phase = 'before'

    def check_time():
        need(time.monotonic() < deadline, 'slot-deadline')

    def state_reason(kind, fault=None):
        reason = f'slot-state-{phase}-return-{kind}'
        return f'{reason}-{fault}' if fault and kind in ('outer-ancestor', 'inner-ancestor') else reason

    def state_of(node, kind):
        check_time()
        node.clear_cache()
        need(desktop.belongs(node.get_process_id(), pid), 'slot-owner')
        try:
            state = node.getState()
        except desktop.ACCESS_ERRORS:
            raise CheckFailure('company-draft-' + state_reason(kind, 'read')) from None
        need(state is not None, state_reason(kind, 'missing'))
        for fault in ('defunct', 'collapsed'):
            flag = getattr(api, 'STATE_' + fault.upper(), None)
            if flag is not None:
                need(not has_state(state, flag, kind), state_reason(kind, fault))
        return state

    def has_state(state, flag, kind):
        try:
            return state.contains(flag)
        except desktop.ACCESS_ERRORS:
            raise CheckFailure('company-draft-' + state_reason(kind, 'read')) from None

    def inspect_slot():
        check_time()
        keyboard(app)
        note_state = None
        parent, root_path = owners[0]
        need(root_path == (0,), 'slot-owner')
        nodes = {}
        for (_, parent_path), (expected, path) in zip(owners, binding.form_route[1:]):
            inner = parent_path[:len(binding.company[1])] == binding.company[1]
            kind = ('company' if parent_path == binding.company[1] else
                    'note' if parent_path == binding.note[1] else
                    'group' if binding.content is not None and parent_path == binding.content[1] else
                    'inner-ancestor' if inner else 'outer-ancestor')
            state = state_of(parent, kind)
            if phase == 'before':
                nodes[parent_path] = parent
            if inner:
                need(has_state(state, api.STATE_VISIBLE, kind), state_reason(kind, 'visibility'))
            if kind == 'note':
                note_state = state
            if kind == 'group':
                need(parent.getRoleName() == binding.content_role
                     and desktop.normalize(parent.name or '') == NOTE_CONTENT, 'slot-owner')
                need(has_state(state, api.STATE_SHOWING, kind) and not any(
                    has_state(state, flag, kind) for name in ('STATE_EDITABLE', 'STATE_FOCUSABLE', 'STATE_FOCUSED')
                    if (flag := getattr(api, name, None)) is not None), state_reason(kind))
            child = parent.getChildAtIndex(path[-1])
            need(child is not None, 'slot-missing')
            if path != form[1]:
                need(child == expected, 'slot-owner')
                parent = child
        need(note_state is not None, 'slot-owner')
        check_time()
        return child, has_state(note_state, api.STATE_BUSY, 'note'), nodes

    try:
        app.visible(save)
        child, busy, nodes = inspect_slot()
        need(child == form[0], 'slot-owner')
        need(not busy, state_reason('note'))
        nodes[form[1]] = child
        for expected, path in binding.inputs:
            if path in nodes:
                need(nodes[path] == expected, 'slot-owner')
                continue
            check_time()
            parent = nodes.get(path[:-1])
            need(parent is not None, 'slot-owner')
            current = parent.getChildAtIndex(path[-1])
            need(current is not None and current == expected
                 and desktop.belongs(current.get_process_id(), pid), 'slot-owner')
            nodes[path] = current
        action = nodes.get(save['path'])
        need(action is not None and action == save['identity'], 'slot-owner')
        action = state_of(action, 'action')
        need(all(has_state(action, flag, 'action') for flag in (
            api.STATE_VISIBLE, api.STATE_SHOWING, api.STATE_ENABLED, api.STATE_SENSITIVE,
            api.STATE_FOCUSED)), 'focus')
        keyboard(app)
        check_time()
        app.key('Return')
        phase = 'after'
        successor = None
        for _ in range(151):
            child, busy, _ = inspect_slot()
            if successor is not None:
                need(not busy, state_reason('note'))
                need(child == successor, 'slot-owner')
            if child != form[0] and not busy:
                state = state_of(child, 'successor')
                if successor is None:
                    successor = child
                if has_state(state, api.STATE_VISIBLE, 'successor'):
                    keyboard(app)
                    check_time()
                    return successor, form[1]
                check_time()
            time.sleep(min(.10, max(0, deadline - time.monotonic())))
        raise CheckFailure('company-draft-slot-deadline')
    except CheckFailure:
        raise
    except Exception:
        raise CheckFailure('company-draft-slot-read') from None


def save_verified_note(app, panel, field, text):
    def verify(tree):
        current = scoped_control(tree, panel, 'Your private note', ENTRIES)
        need(current['identity'] == field['identity'] and current.get('raw_note') == text, 'text')
        verify_editor_proof(tree, panel, current, field)
        return current

    with exact_inventory(app):
        if 'note_editor_proof' in field:
            save, tree = focus(app, panel, 'Save note', inspect_tree=verify)
        else:
            save, tree = focus(app, panel, 'Save note')
    current = verify(tree)
    if 'note_editor_proof' in field:
        require_bound_note_focus(tree, save)
    binding = note_save_route(tree, panel, current, text)
    deadline = time.monotonic() + 15
    replacement = activate_note_save(app, binding, save, deadline)
    identity, path = replacement
    need(path == binding.form_route[-1][1] and identity != binding.form_route[-1][0], 'slot-owner')
    return binding._replace(pinned={**binding.pinned, path: identity}, replacement=replacement), deadline


def observed_note_status(tree, statuses):
    result = []
    for status in statuses:
        wording = set().union(*(values(row) for row in tree if inside(row, status['path'])
                                 and row['role'] in TEXT_CUES and 'VISIBLE' in row['states']))
        if wording:
            result.append((status, wording))
    return result


def note_save_observation(tree, panel, binding, text):
    stage = 'unconfirmed'
    company, note = note_binding(tree, panel, stage)
    need((native_binding(company, stage), native_binding(note, stage)) == (binding.company, binding.note), stage)
    observed = {row['path']: row.get('identity') for row in tree}
    need(all(path in observed and observed[path] == identity for path, identity in binding.pinned.items()), stage)
    local = [row for row in tree if inside(row, note['path'])]
    content = None
    if binding.content is not None:
        content = only((row for row in local if row['role'] in NOTE_GROUP_ROLES and row['name'] == NOTE_CONTENT), stage)
        need(native_binding(content, stage) == binding.content and content['role'] == binding.content_role
             and content.get('observed_name') == NOTE_CONTENT and VISIBLE <= content['states']
             and not {'EDITABLE', 'FOCUSABLE', 'FOCUSED', 'DEFUNCT', 'COLLAPSED'} & content['states'], stage)
    if binding.replacement is not None:
        identity, path = binding.replacement
        successor = only((row for row in local if row['path'] == path), stage)
        need(successor['identity'] == identity and 'VISIBLE' in successor['states']
             and not any(row['role'] == 'form' and 'VISIBLE' in row['states'] for row in local), stage)
    statuses = [row for row in tree if row['role'] in NOTE_STATUSES and 'VISIBLE' in row['states']
                and inside(row, company['path'])]
    announcements = observed_note_status(tree, statuses)
    own = [(row, words) for row, words in announcements if row in local]
    outside = [(row, words) for row, words in announcements if row not in local]
    need(not any(NOTE_OUTCOMES & words for _, words in outside), stage)
    progress = [(row, words) for row, words in outside if row['path'] == binding.progress or NOTE_SAVING in words]
    if 'BUSY' in note['states']:
        need(binding.replacement is None and not own and len(progress) <= 1 and
             all(row['path'] == binding.progress and words == {NOTE_SAVING} for row, words in progress), stage)
        return None

    need(not progress and present(local, panel[0]) and present(local, NOTE_PRIVACY), stage)
    editors = [row for row in local if row['role'] in ENTRIES and row['name'] == 'Your private note']
    edits = [row for row in local if row['role'] in BUTTONS and row['name'] == 'Edit note'
             and 'VISIBLE' in row['states']]
    if editors:
        editor = only(editors, stage)
        need(binding.replacement is None and not own and not edits and native_binding(editor, stage) == binding.editor
             and {'VISIBLE', 'EDITABLE'} <= editor['states'] and editor.get('raw_note') == text, stage)
        return None
    status, words = only(own, stage)
    need(words == {NOTE_SAVED}, stage)
    reading = only((row for row in local if row['role'] in TEXT_CUES and row['role'] not in NOTE_STATUSES
                    and 'VISIBLE' in row['states'] and row.get('raw_note') == text
                    and not any(inside(row, path) for path in binding.description_paths)
                    and not any(inside(row, item['path']) for item in statuses)), stage)
    edit = only(edits, stage)
    need(ENABLED <= edit['states'], stage)
    if content is not None:
        need(all(inside(row, content['path']) and row['path'] != content['path']
                 for row in (reading, edit)) and not inside(status, content['path']), stage)
    return tuple(native_binding(row, stage) for row in (status, reading, edit))


@contextmanager
def exact_note_result(app, text, route=None):
    previous = getattr(app, '_word_draft_note_result', None)
    previous_route = getattr(app, '_word_draft_note_readback', None)
    app._word_draft_note_result = text
    app._word_draft_note_readback = route
    try:
        with exact_inventory(app):
            yield
    finally:
        app._word_draft_note_result = previous
        app._word_draft_note_readback = previous_route


def await_note_save(app, panel, binding, deadline, text):
    stage = 'unconfirmed'
    result = None
    while time.monotonic() < deadline:
        try:
            tree = destination_tree(app, visit=None, surface='private-note-save', deadline=deadline, note_route=binding)
        except _UnscopedTreeFailure as failure:
            if failure.invariant not in PASSIVE_NOTE_INVARIANTS:
                raise
            raise CheckFailure(f'company-draft-passive-tree-{failure.invariant}') from None
        need(time.monotonic() < deadline, stage)
        result = note_save_observation(tree, panel, binding, text)
        if result is not None:
            break
        need(binding.replacement is None, stage)
        time.sleep(.10)
    need(result is not None and time.monotonic() < deadline, stage)

    with exact_note_result(app, text, binding):
        tree = snapshot(app)
    try:
        confirmed = note_save_observation(tree, panel, binding, text)
    except CheckFailure as failure:
        if str(failure) != 'company-draft-unconfirmed':
            raise
        raise _UnscopedTreeFailure('inventory') from None
    if confirmed != result or time.monotonic() >= deadline:
        raise _UnscopedTreeFailure('inventory')


def opened_note_evidence(app, panel, stage, *words, anchors=None):
    deadline = time.monotonic() + 15
    anchor = await_destination(app, panel, visit=None, surface='private-note', deadline=deadline)
    with exact_inventory(app):
        tree = snapshot(app)
        branch = scope(tree, panel, stage)
        if anchors is not None:
            verified_note_view(tree, panel, anchors, reading=True)
    region = named_region(branch, NOTE_REGION, stage)
    need(time.monotonic() < deadline and (region.get('identity'), region['path']) == anchor
         and 'BUSY' not in region['states'] and all(present(branch, word) for word in words), stage)


def private_note_editor_anchors(tree, panel, previous=None):
    company_name, _ = panel
    bound = []

    def hold(row, stage):
        identity = native_binding(row, stage) if row is not None else None
        if previous is not None:
            need(identity == previous[len(bound)], stage)
        bound.append(identity)

    def region(label, branch):
        return only((row for row in branch if row['role'] in NAMED_REGIONS and row['name'] == label
                     and 'VISIBLE' in row['states']), 'control')

    company = region(COMPANY_REGION, tree)
    need('BUSY' not in company['states'], 'control')
    company_rows = [row for row in tree if inside(row, company['path'])]
    note = region(NOTE_REGION, tree)
    need(note in company_rows, 'control')
    branch = [row for row in company_rows if inside(row, note['path'])]
    hold(company, 'control')
    hold(note, 'control')

    heading = only((row for row in tree if row['role'] == 'heading'
                    and company_name in values(row) and 'VISIBLE' in row['states']), 'company-heading')
    name, separator, label = company_name.partition(' · ')
    need(separator and heading['path'][:-1] == company['path'] and heading['name'] == company_name
         and heading['text'] in ('', company_name, name), 'company-heading')
    hold(heading, 'company-heading')
    slot = (*company['path'], heading['path'][-1] + 1)
    captions = [row for row in company_rows if label in values(row)
                or (row['role'] == 'paragraph' and inside(row, slot) and not inside(row, note['path']))]
    caption = None
    if captions or heading['text'] == name:
        caption = only(iter(captions), 'company-caption')
        need(caption['path'] == slot and caption['role'] == 'paragraph'
             and 'VISIBLE' in caption['states'] and values(caption) == {label}, 'company-caption')
    hold(caption, 'company-caption')

    note_title = only((row for row in branch if row['path'] == (*note['path'], 0)
                       and row['role'] == 'heading' and values(row) == {NOTE_REGION}
                       and 'VISIBLE' in row['states']), 'note-heading')
    hold(note_title, 'note-heading')
    for text, stage in ((company_name, 'employer'), (NOTE_PRIVACY, 'privacy')):
        description = only((row for row in branch if row['role'] == 'paragraph'
                            and values(row) == {text} and ENABLED <= row['states']
                            and row['path'][:-1] == note['path']), stage)
        hold(description, stage)
    identities = [item[0] for item in bound if item is not None]
    need(len(set(identities)) == len(identities), 'control')
    return note, branch, tuple(bound)


def note_editor_targets(field):
    return tuple(field.get('note_form_targets', field.get('note_description_targets', ())))


def note_structural_anchors(field):
    proof = field.get('note_form_proof')
    return proof.anchors if proof is not None and proof.route == 'structural' else ()


def editor_proof(tree, panel, field, anchors):
    actions = [scoped_control(tree, panel, name) for name in ('Save note', 'Cancel')]
    bindings = tuple(native_binding(row, 'control') for row in (field, *actions))
    identities = [item[0] for item in (*anchors, *bindings) if item is not None]
    need(len(set(identities)) == len(identities), 'control')
    structural_anchors = note_structural_anchors(field)
    if structural_anchors:
        need(structural_anchors == anchors[-2:], 'control')
    else:
        need(note_editor_targets(field) == tuple(identity for identity, _ in anchors[-2:]), 'control')
    return anchors, bindings, field.get('note_form_proof')


def require_bound_note_focus(tree, control):
    try:
        require_note_focus(tree, control)
    except CheckFailure as error:
        if str(error) not in ('company-draft-focus-rival', 'company-draft-focus-target',
                              'company-draft-focus-ancestor'):
            raise
        raise CheckFailure('company-draft-focus') from None


def later_note_editor_anchors(tree, panel, previous=None, *, reason='control'):
    try:
        return private_note_editor_anchors(tree, panel, previous)
    except CheckFailure as error:
        if str(error) not in (
                'company-draft-control', 'company-draft-company-heading', 'company-draft-company-caption',
                'company-draft-note-heading', 'company-draft-employer', 'company-draft-privacy'):
            raise
        raise CheckFailure('company-draft-' + reason) from None


def verify_editor_proof(tree, panel, current, original):
    previous = original.get('note_editor_proof')
    if previous is not None:
        _, _, anchors = later_note_editor_anchors(tree, panel, previous[0])
        need(editor_proof(tree, panel, current, anchors) == previous, 'control')


def open_empty_note_editor(app, panel):
    def focused(tree, control):
        require_note_focus(tree, control)
        app.visible(control)
        keyboard(app, stage='focus-keyboard-window')

    def start():
        add, tree = focus(app, panel, 'Add note')
        note, branch, bound = private_note_editor_anchors(tree, panel)
        need('BUSY' not in note['states'] and add is scoped_control(tree, panel, 'Add note')
             and present(branch, 'No private note saved.'), 'control')
        native_binding(add, 'control')
        need(not any(row['name'] in ('Your private note', 'Save note', 'Cancel') for row in branch), 'control')
        focused(tree, add)
        deadline = time.monotonic() + 15
        app.key('Return')
        return branch, bound, deadline

    def observe(before, bound, deadline):
        original_buttons = {(native_binding(row, 'control'), row['name'])
                            for row in before if row['role'] in BUTTONS}
        original_add = next(binding for binding, name in original_buttons if name == 'Add note')

        def read(*, allow_pending):
            need(time.monotonic() < deadline, 'focus-deadline')
            tree = snapshot(app)
            need(time.monotonic() < deadline, 'focus-deadline')
            note, branch, _ = private_note_editor_anchors(tree, panel, bound)
            if allow_pending and (branch == before or 'BUSY' in note['states']):
                waiting = [(native_binding(row, 'control'), row['name'])
                           for row in branch if row['role'] in BUTTONS]
                need(len(waiting) == len(set(waiting)) and set(waiting) <= original_buttons
                     and not any(row['name'] == 'Your private note' for row in branch), 'control')
                active_add = next((row for row in branch
                                   if row['name'] == 'Add note' and row['role'] in BUTTONS
                                   and 'FOCUSED' in row['states']
                                   and native_binding(row, 'focus-rival') == original_add), None)
                require_note_focus(tree, active_add)
                return None
            need('BUSY' not in note['states'], 'control')
            need(not any(row['name'] == 'Add note' for row in branch), 'control')
            originals = tuple(identity for identity, _ in bound[-2:])
            context = ('first' if allow_pending else 'recheck', originals)
            field = scoped_control(tree, panel, 'Your private note', ENTRIES, description_context=context)
            if note_structural_anchors(field):
                original_slots = {native_binding(row, 'control') for row in before if VISIBLE <= row['states']}
                need(all(anchor in original_slots for anchor in bound[-3:]), f'form-{context[0]}-form-ancestry')
            elif note_editor_targets(field) != originals:
                refuse_note_description(field, branch, (panel[0], NOTE_PRIVACY), context)
            need(field.get('raw_note') == '', 'text')
            save = scoped_control(tree, panel, 'Save note')
            cancel = scoped_control(tree, panel, 'Cancel')
            need([row for row in branch if row['role'] in BUTTONS] == [save, cancel], 'control')
            focused(tree, field)
            field['note_editor_proof'] = editor_proof(tree, panel, field, bound)
            need(time.monotonic() < deadline, 'focus-deadline')
            return field

        while True:
            result = read(allow_pending=True)
            if result is not None:
                break
            remaining = deadline - time.monotonic()
            need(remaining > 0, 'focus-deadline')
            time.sleep(min(.06, remaining))
        field = read(allow_pending=False)
        need(field['note_editor_proof'] == result['note_editor_proof'], 'control')
        return field

    with exact_inventory(app):
        before, bound, deadline = note_step('add', start)
        return note_step('editing', lambda: observe(before, bound, deadline))


def private_save(app, company):
    panel = (company, 'Private note')
    note_step('open', lambda: press(app, panel, 'Open private note'))
    note_step('open', lambda: opened_note_evidence(app, panel, 'control', 'No private note saved.'))
    field = open_empty_note_editor(app, panel)
    note_step('text-input', lambda: write_note_text(app, NOTE))
    note_step('readback', lambda: checked_note_text(app, panel, field, NOTE))
    binding, deadline = note_step('save', lambda: save_verified_note(app, panel, field, NOTE))
    note_step('save-result', lambda: await_note_save(app, panel, binding, deadline, NOTE))


def verified_note_view(tree, panel, anchors, *, reading):
    note, branch, bound = later_note_editor_anchors(tree, panel, anchors, reason='note')
    prompt = NOTE if reading else 'Discard your unsaved note changes?'
    buttons = ('Edit note', 'Remove note', 'Close private note') if reading else ('Keep editing', 'Discard changes')
    # A status or a text node under a button is never the displayed body.
    excluded = [path for _, path in bound[-3:]]
    excluded.extend(item['path'] for item in branch if item['role'] in NOTE_STATUSES + BUTTONS)
    body = only((item for item in branch if item['role'] in TEXT_CUES and 'VISIBLE' in item['states']
                 and values(item) and not any(inside(item, path) for path in excluded)), 'note')
    native_binding(body, 'note')
    need(values(body) == {prompt} and (not reading or body.get('raw_note') == NOTE), 'note')
    need('BUSY' not in note['states']
         and not any('EDITABLE' in item['states'] or item['name'] == 'Your private note' for item in branch)
         and tuple(item['name'] for item in branch if item['role'] in BUTTONS) == buttons, 'note')
    for label in buttons:
        scoped_control(tree, panel, label)
    return branch, bound


def resume_note_editor(app, panel, action, expected, anchors=None):
    """Press once. Only the exact prior view may be observed while it is replaced."""
    editing = action == 'Edit note'
    need(editing or action == 'Keep editing', 'control')

    with exact_inventory(app):
        trigger, tree = focus(app, panel, action)
        before, bound = verified_note_view(tree, panel, anchors, reading=editing)
        require_bound_note_focus(tree, trigger)
        deadline = time.monotonic() + 15
        app.key('Return')

        def observe(pending):
            need(time.monotonic() < deadline, 'focus')
            inventory = snapshot(app)
            note, branch, _ = later_note_editor_anchors(inventory, panel, bound, reason='note')
            need('BUSY' not in note['states'], 'note')
            if pending and branch == before:
                current = scoped_control(inventory, panel, action)
                require_bound_note_focus(inventory, current)
                keyboard(app)
                need(time.monotonic() < deadline, 'focus')
                return None
            field = scoped_control(inventory, panel, 'Your private note', ENTRIES)
            need(field.get('raw_note') == expected, 'text')
            save = scoped_control(inventory, panel, 'Save note')
            cancel = scoped_control(inventory, panel, 'Cancel')
            need([item for item in branch if item['role'] in BUTTONS] == [save, cancel], 'control')
            require_bound_note_focus(inventory, field)
            app.visible(field)
            keyboard(app)
            field['note_editor_proof'] = editor_proof(inventory, panel, field, bound)
            need(time.monotonic() < deadline, 'focus')
            return field

        while (first := observe(True)) is None:
            remaining = deadline - time.monotonic()
            need(remaining > 0, 'focus')
            time.sleep(min(.10, remaining))
        current = observe(False)
        need(current['note_editor_proof'] == first['note_editor_proof'], 'control')
        return current


def private_edit_step(step, operation):
    try:
        return operation()
    except CheckFailure as error:
        reason = 'company-draft-private-edit-' + step
        if reason not in EDIT_REFUSALS or str(error) not in (
                'company-draft-control', 'company-draft-focus', 'company-draft-text',
                'company-draft-note', 'company-draft-tree'):
            raise
        raise CheckFailure(reason) from None


def leave_private_editor(app, company, panel, original):
    """Prove the same dirty editor at each Tab and the original decision after one Return."""
    stage = 'traversal'
    prepare_label = 'Prepare an open application'
    proof = original['note_editor_proof']
    note_anchors = proof[0]

    def refuse(fault):
        reason = f'company-draft-private-edit-leave-{stage}-{fault}'
        assert reason in EDIT_REFUSALS
        raise CheckFailure(reason) from None

    def checked(fault, operation):
        try:
            return operation()
        except CheckFailure as error:
            if error.reason.startswith('company-draft-private-edit-leave-'):
                raise
            if error.reason == 'company-draft-tree':
                refuse('tree')
            if error.reason in NOTE_FORM_REASONS and error.reason.endswith('-visibility'):
                refuse('visibility')
            refuse(fault)

    def application(tree, before=None):
        anchors = checked('identity', lambda: application_anchors(tree, company, 'control'))
        application, heading = anchors[-2:]
        parent = application['path']
        controls = [row for row in tree if row['role'] in BUTTONS and row['name'] == prepare_label]
        if len(controls) != 1:
            if not controls and before is None:
                return None
            refuse('control' if stage == 'traversal' else 'ownership')
        action = controls[0]
        if not inside(action, parent):
            refuse('identity')
        expected = checked('identity', lambda: anchor_bindings((*anchors, action), 'control'))
        fault = 'control' if stage == 'traversal' else 'ownership'
        status, words = checked(fault, lambda: application_status(tree, application, heading, 'control'))
        observed = expected, status
        original_slots = (*expected, *((status,) if status is not None else ()))
        if (before is not None and before != observed
                or len({identity for identity, _ in original_slots}) != len(original_slots)
                or any(sum(row.get('identity') == identity for row in tree) != 1
                       or sum(row['path'] == path for row in tree) != 1 for identity, path in original_slots)):
            refuse('identity')
        stages = (INTRODUCTION_HEADING, 'Review your draft', 'Draft result', 'Saved drafts', 'Leave this draft?')
        if (words or 'BUSY' in application['states']
                or any(inside(row, parent) and 'VISIBLE' in row['states']
                       and row['role'] in (*NAMED_REGIONS, 'heading')
                       and any(label in values(row) for label in stages) for row in tree)):
            refuse(fault)
        if not ENABLED <= action['states']:
            refuse('visibility' if 'VISIBLE' not in action['states'] else fault)
        return action, observed

    def editor(tree):
        note, branch, anchors = checked('identity', lambda: later_note_editor_anchors(tree, panel, note_anchors))
        if ('BUSY' in note['states'] or any('VISIBLE' not in row['states'] for row in branch
                                          if row['name'] in ('Your private note', 'Save note', 'Cancel'))):
            refuse('visibility')
        original_form = proof[2]
        if original_form is not None and original_form.route == 'structural':
            slots = set((*original_form.controls, *original_form.form_path, *original_form.anchors))
            bound_rows = [row for row in branch if (row.get('identity'), row['path']) in slots]
            if (len(bound_rows) == len(slots)
                    and all(sum(candidate.get('identity') == row['identity'] for candidate in tree) == 1
                            and sum(candidate['path'] == row['path'] for candidate in tree) == 1
                            for row in bound_rows)
                    and any('VISIBLE' in row['states'] and 'SHOWING' not in row['states'] for row in bound_rows)):
                refuse('visibility')
        context = ('recheck', tuple(identity for identity, _ in note_anchors[-2:]))
        field = checked('control' if stage == 'traversal' else 'ownership',
                        lambda: scoped_control(tree, panel, 'Your private note', ENTRIES, description_context=context))
        current = checked('identity', lambda: editor_proof(tree, panel, field, anchors))
        if current != proof:
            refuse('identity')
        if field.get('raw_note') != UNSAVED:
            refuse('text' if stage == 'traversal' else 'ownership')
        return branch

    with exact_inventory(app):
        def observe_original(tree):
            editor(tree)
            return application(tree)

        _, binding = checked('control', lambda: wait(app, observe_original, 'control'))
        deadline = time.monotonic() + 24
        for _ in range(60):
            if time.monotonic() >= deadline:
                refuse('focus')
            inventory = checked('tree', lambda: snapshot(app))
            previous_note = editor(inventory)
            action, _ = application(inventory, binding)
            if 'FOCUSED' in action['states']:
                if 'SHOWING' not in action['states']:
                    refuse('visibility')
                checked('focus', lambda: require_bound_note_focus(inventory, action))
                checked('visibility', lambda: app.visible(action))
                checked('focus', lambda: keyboard(app))
                break
            owners = [row for row in inventory if 'FOCUSED' in row['states'] and row['role'] not in NOTE_FOCUS_CONTAINERS]
            company_path = binding[0][0][1]
            if len(owners) != 1 or not inside(owners[0], company_path):
                refuse('focus')
            checked('focus', lambda: require_bound_note_focus(inventory, owners[0]))
            checked('focus', lambda: keyboard(app))
            app.key('Tab')
            time.sleep(.06)
        else:
            refuse('focus')
        if time.monotonic() >= deadline:
            refuse('focus')
        decision_deadline = time.monotonic() + 15
        app.key('Return')
        stage = 'decision'
        while time.monotonic() < decision_deadline:
            inventory = checked('tree', lambda: snapshot(app))
            action, _ = application(inventory, binding)
            _, branch, _ = checked('identity', lambda: later_note_editor_anchors(inventory, panel, note_anchors))
            if any(row['name'] == 'Your private note' or 'EDITABLE' in row['states'] for row in branch):
                if editor(inventory) != previous_note:
                    refuse('ownership')
                checked('focus', lambda: require_bound_note_focus(inventory, action))
                checked('visibility', lambda: app.visible(action))
                checked('focus', lambda: keyboard(app))
            else:
                checked('ownership', lambda: verified_note_view(inventory, panel, note_anchors, reading=False))
                keep = checked('ownership', lambda: scoped_control(inventory, panel, 'Keep editing'))
                if 'SHOWING' not in keep['states']:
                    refuse('visibility')
                checked('focus', lambda: require_bound_note_focus(inventory, keep))
                checked('visibility', lambda: app.visible(keep))
                checked('focus', lambda: keyboard(app))
                if time.monotonic() >= decision_deadline:
                    refuse('focus')
                return
            time.sleep(.10)
        refuse('ownership')


def discard_private_edit(app, company):
    panel = (company, NOTE_REGION)
    field = private_edit_step('edit', lambda: resume_note_editor(app, panel, 'Edit note', NOTE))
    anchors = field['note_editor_proof'][0]

    def select():
        app.key('ctrl+a')
        checked_note_text(app, panel, field, NOTE)

    def replace():
        write_note_text(app, UNSAVED)
        checked_note_text(app, panel, field, UNSAVED)

    def verify_unsaved(tree):
        current = scoped_control(tree, panel, 'Your private note', ENTRIES)
        verify_editor_proof(tree, panel, current, field)
        need(current.get('raw_note') == UNSAVED, 'note')

    def request_decision(region, action):
        with exact_inventory(app):
            focus(app, region, action, inspect_tree=verify_unsaved)
            app.key('Return')
        evidence(app, panel, 'note', 'Discard your unsaved note changes?')

    private_edit_step('selection', select)
    private_edit_step('replacement', replace)
    leave_private_editor(app, company, panel, field)
    field = private_edit_step('keep', lambda: resume_note_editor(app, panel, 'Keep editing', UNSAVED, anchors))
    private_edit_step('cancel', lambda: request_decision(panel, 'Cancel'))

    def discard():
        with exact_inventory(app):
            action, tree = focus(app, panel, 'Discard changes')
            verified_note_view(tree, panel, anchors, reading=False)
            require_bound_note_focus(tree, action)
            app.key('Return')

    private_edit_step('discard', discard)
    private_edit_step('original', lambda: opened_note_evidence(app, panel, 'note', NOTE, anchors=anchors))


def cv_options(tree, heading, documents, expected):
    chooser = scoped_control(tree, heading, 'Your CV', SELECTS)
    need(chooser['role'] == 'list box', 'choice')
    options = [row for row in tree if inside(row, chooser['path']) and row['role'] in OPTIONS]
    labels = [row['name'] for row in options]
    need(len(labels) == len(set(labels)) == 3 and labels[0] == 'Choose a CV version'
         and set(labels[1:]) == {document_label(item) for item in documents}
         and all('VISIBLE' in row['states'] and row.get('identity') is not None for row in options)
         and chooser['selected'] == {expected}, 'choice')
    return options


def choose_cv(app, documents, target, *, initial, company=None):
    heading = (company or company_heading(ORIGINAL), 'Write your introduction')
    control, tree = focus(app, heading, 'Your CV', SELECTS)

    def verify(tree, expected):
        chooser = scoped_control(tree, heading, 'Your CV', SELECTS)
        need(chooser['identity'] == control['identity'] and chooser['path'] == control['path']
             and chooser['role'] == 'list box' and 'FOCUSED' in chooser['states'], 'choice')
        return cv_options(tree, heading, documents, expected)

    options = verify(tree, initial)
    identities = [(row['path'], row['identity'], row['name']) for row in options]
    distance = option_distance(options, target, initial)
    labels = [row['name'] for row in options]
    direction = 1 if distance > 0 else -1
    for step in range(abs(distance)):
        app.key('Down' if distance > 0 else 'Up')
        expected = labels[labels.index(initial) + direction * (step + 1)]

        def selected(tree):
            chooser = scoped_control(tree, heading, 'Your CV', SELECTS)
            need(chooser['identity'] == control['identity'] and chooser['path'] == control['path']
                 and 'FOCUSED' in chooser['states'], 'choice')
            current = [row for row in tree if inside(row, chooser['path']) and row['role'] in OPTIONS]
            need([(row['path'], row.get('identity'), row['name']) for row in current] == identities
                 and all('VISIBLE' in row['states'] for row in current), 'choice')
            return True if chooser['selected'] == {expected} else None

        wait(app, selected, 'choice')
        _, tree = focus(app, heading, 'Your CV', SELECTS)
        need([(row['path'], row['identity'], row['name']) for row in verify(tree, expected)] == identities,
             'choice')


def has_private_material(branch):
    return any(private in value for row in branch if 'VISIBLE' in row['states']
               for value in (*values(row), row.get('raw_introduction') or '')
               for private in (NOTE, UNSAVED, REASON))


def application_anchors(tree, company, stage):
    company_region = named_region(tree, company, stage, label=COMPANY_REGION)
    company_rows = scope(tree, company, stage)
    company_heading = only((row for row in company_rows if row['role'] == 'heading'
                            and company in values(row) and 'VISIBLE' in row['states']), stage)
    application = named_region(company_rows, APPLICATION_HEADING, stage)
    heading = only((row for row in company_rows if row['role'] == 'heading'
                    and APPLICATION_HEADING in values(row) and 'VISIBLE' in row['states']), stage)
    need(heading['path'][:-1] == application['path'], stage)
    return company_region, company_heading, application, heading


def anchor_bindings(anchors, stage):
    return tuple(native_binding(row, stage) for row in anchors)


def application_status(tree, application, heading, stage):
    statuses = [row for row in tree if inside(row, application['path'])
                and row['role'] in NOTE_STATUSES and 'VISIBLE' in row['states']]
    if not statuses:
        return None, set()
    status = only(statuses, stage)
    need(status['path'] == (*application['path'], heading['path'][-1] + 1), stage)
    words = {word for row in tree if inside(row, status['path']) and 'VISIBLE' in row['states']
             and row['role'] in TEXT_CUES for word in values(row)}
    return native_binding(status, stage), words


def prepare_introduction(app, company, documents):
    stage = 'prepare'
    with exact_inventory(app):
        action, before = focus(app, company, 'Prepare an open application')
    anchors = application_anchors(before, company, stage)
    _, company_anchor, application, heading = anchors
    parent = application['path']
    need(inside(action, parent), stage)
    pinned = {row['path']: row for row in before if any(inside(anchor, row['path'])
                                                       for anchor in (company_anchor, heading))}
    original_anchors = anchor_bindings(anchors, stage)

    def reject_competing_stages(tree):
        need(not any(inside(row, parent) and 'VISIBLE' in row['states']
                     and row['role'] in NAMED_REGIONS
                     and row['name'] in ('Review your draft', 'Draft result', 'Saved drafts', 'Leave this draft?')
                     for row in tree), stage)

    def status(tree):
        current = application_anchors(tree, company, stage)
        need(anchor_bindings(current, stage) == original_anchors, stage)
        return application_status(tree, *current[-2:], stage)

    original_status, words = status(before)
    need(not words, stage)
    deadline = time.monotonic() + 15
    app.key('Return')
    while time.monotonic() < deadline:
        cues = destination_tree(app, visit=None, surface='prepare', deadline=deadline, prepare_route=pinned)
        observed, words = status(cues)
        reject_competing_stages(cues)
        need(original_status is None or observed is None or observed == original_status, stage)
        need(time.monotonic() < deadline, stage)
        if present(cues, INTRODUCTION_HEADING):
            ready = named_region(cues, INTRODUCTION_HEADING, stage)
            ready_heading = only((row for row in cues if inside(row, ready['path'])
                                  and row['role'] == 'heading' and INTRODUCTION_HEADING in values(row)
                                  and 'VISIBLE' in row['states']), stage)
            need(inside(ready, parent) and not words, stage)
            ready_status = observed
            break
        need(observed is not None and words == {PREPARING}, stage)
        original_status = observed
        time.sleep(.10)
    else:
        raise CheckFailure('company-draft-prepare')

    with exact_inventory(app):
        tree = snapshot(app)
    need(time.monotonic() < deadline, stage)
    settled_status, words = status(tree)
    need(settled_status == ready_status and not words, stage)
    current = named_region(tree, INTRODUCTION_HEADING, stage)
    need(native_binding(current, stage) == native_binding(ready, stage), stage)
    branch = scope(tree, (company, INTRODUCTION_HEADING), stage)
    heading = only((row for row in branch if row['role'] == 'heading'
                    and INTRODUCTION_HEADING in values(row) and 'VISIBLE' in row['states']), stage)
    need(native_binding(heading, stage) == native_binding(ready_heading, stage), stage)
    reject_competing_stages(tree)
    need(not any(inside(row, parent) and 'VISIBLE' in row['states'] and row['role'] in BUTTONS
                 and 'Prepare an open application' in values(row) for row in tree), stage)
    source = named_region(branch, 'Official application instructions', stage)
    source_rows = [row for row in branch if inside(row, source['path'])]
    need(all(present(source_rows, word) for word in ('Observed', 'Nov 14, 2023', INSTRUCTIONS, DESTINATION))
         and present(branch, f'{GOAL} · {company}') and not has_private_material(branch), stage)
    editor = (company, INTRODUCTION_HEADING)
    field = scoped_control(tree, editor, 'Your introduction', ENTRIES)
    need('EDITABLE' in field['states'] and field.get('raw_introduction') == '', stage)
    cv_options(tree, editor, documents, 'Choose a CV version')
    need(time.monotonic() < deadline, stage)
    return original_anchors, settled_status or original_status


def draft_revision_time(text, revision):
    prefix = f'Revision {revision} · '
    if not text.startswith(prefix) or not text.endswith(' UTC'):
        return False
    value = text[len(prefix):-4]
    for pattern in ('%b %d, %Y, %I:%M %p', '%b %d, %Y, %H:%M'):
        try:
            datetime.strptime(value, pattern)
            return True
        except ValueError:
            continue
    return False


def _rebase(binding, original, current):
    identity, path = binding
    return identity, (*current, *path[len(original):])


def _direct_siblings(tree, parent, index, stage):
    siblings = sorted((row for row in tree if len(row['path']) == len(parent) + 1 and row['path'][:-1] == parent
                       and row['path'][-1] < index), key=lambda row: row['path'])
    need([row['path'][-1] for row in siblings] == list(range(index)), stage)
    return siblings


def _quiet_note_progress(tree, status):
    return status['role'] in NOTE_STATUSES and not any(
        values(row) for row in tree if inside(row, status['path']) and 'VISIBLE' in row['states']
    )


def _note_block(tree, company, application):
    stage = 'save-before'
    parent, index = application[:-1], application[-1]
    matches = [row for row in tree if inside(row, company) and row['role'] in NAMED_REGIONS
               and row['name'] == NOTE_REGION and 'VISIBLE' in row['states']]
    if not matches:
        return None
    note = only(matches, stage)
    if not inside(note, parent) or len(note['path']) <= len(parent) or note['path'][len(parent)] >= index:
        return None
    named_region([row for row in tree if inside(row, note['path'])], NOTE_REGION, stage)
    direct = _direct_siblings(tree, parent, index, stage)
    start = note['path'][len(parent)]
    block = direct[start:]
    need(bool(block), stage)
    if block[0] is note:
        need(len(block) == 1 or len(block) == 2 and _quiet_note_progress(tree, block[1]), stage)
    else:
        need(len(block) == 1 and block[0]['role'] in (*NAMED_REGIONS, 'panel', 'filler')
             and not block[0].get('name') and note['path'][:-1] == block[0]['path']
             and note['path'][-1] == 0, stage)
        children = [row for row in tree if row['path'][:-1] == block[0]['path']]
        others = [row for row in children if row is not note]
        need(not others or len(others) == 1 and others[0]['path'][-1] == 1
             and _quiet_note_progress(tree, others[0]), stage)
    ancestry = tuple(native_binding(only((row for row in tree if row['path'] == parent[:length]), stage), stage)
                     for length in range(len(company), len(parent) + 1))
    return (
        native_binding(note, stage), ancestry,
        tuple(native_binding(row, stage) for row in direct),
        tuple(native_binding(row, stage)[0] for row in block), len(block),
    )


def _save_route(tree, current, original, note_block, previous):
    stage = 'save-binding'
    new = anchor_bindings(current, stage)
    app = new[2][1]
    old = original[2][1]
    need(new[:2] == original[:2] and app[:-1] == old[:-1], stage)
    need(new[2:] == tuple(_rebase(binding, old, app) for binding in original[2:]), stage)
    need(previous == old or app == previous, stage)
    if note_block is None:
        need(app == old, stage)
        return app, False

    original_note, ancestry, preceding, removed_ids, removed_count = note_block
    for binding in ancestry:
        parent = only((row for row in tree if row['path'] == binding[1]), stage)
        need(native_binding(parent, stage) == binding, stage)
    current_prefix = tuple(native_binding(row, stage) for row in _direct_siblings(tree, app[:-1], app[-1], stage))
    current_notes = [row for row in tree if inside(row, new[0][1]) and row['role'] in NAMED_REGIONS
                     and row['name'] == NOTE_REGION and 'VISIBLE' in row['states']]
    if app == old:
        need(current_prefix == preceding, stage)
        need(not current_notes or [native_binding(row, stage) for row in current_notes] == [original_note], stage)
    else:
        need(app[-1] == old[-1] - removed_count and current_prefix == preceding[:-removed_count], stage)
        need(not current_notes and not any(row.get('identity') in (*removed_ids, original_note[0]) for row in tree), stage)
    return app, not current_notes


def save_verified_draft(app, company, review, revision, prepared):
    stage = 'save-before'
    try:
        with exact_inventory(app):
            action, before = focus(app, review, 'Save draft')
    except CheckFailure:
        raise CheckFailure('company-draft-save-before') from None
    anchors = application_anchors(before, company, stage)
    company_region, _, application, heading = anchors
    review_region = named_region(before, review[1], stage)
    original_path = application['path']
    need(inside(review_region, original_path) and inside(action, review_region['path']), stage)
    original_anchors, original_status = prepared
    observed_status, words = application_status(before, application, heading, stage)
    need(anchor_bindings(anchors, stage) == original_anchors and not words, stage)
    need(original_status is None or observed_status is None or observed_status == original_status, stage)
    original_status = observed_status or original_status
    note_block = _note_block(before, company_region['path'], original_path)
    old_review = native_binding(review_region, stage)

    pending = 'Saving this private draft…'
    confirmation = 'Saved on this device. Nothing sent.'
    result_name = 'Draft result'
    deadline = time.monotonic() + 15
    previous_path, retired_note = original_path, False
    app.key('Return')
    while time.monotonic() < deadline:
        with exact_inventory(app):
            tree = snapshot(app)
        current = application_anchors(tree, company, 'save-binding')
        path, retired = _save_route(tree, current, original_anchors, note_block, previous_path)
        need((not retired_note or retired) and time.monotonic() < deadline, 'save-binding')
        previous_path, retired_note = path, retired_note or retired
        status, words = application_status(tree, *current[-2:], 'save-status')
        expected_status = _rebase(original_status, original_path, path) if original_status else None
        need(status is not None and (expected_status is None or status == expected_status), 'save-status')
        if original_status is None:
            original_status = _rebase(status, path, original_path)
        if words == {pending}:
            active_review = named_region(tree, review[1], 'save-pending')
            need(native_binding(active_review, 'save-pending') == _rebase(old_review, original_path, path)
                 and not present(tree, result_name), 'save-pending')
            time.sleep(.10)
            continue

        need(words == {confirmation}, 'save-status')
        result = named_region(tree, result_name, 'save-result')
        need(inside(result, path) and not present(tree, review[1]), 'save-result')
        local = [row for row in tree if inside(row, result['path']) and 'VISIBLE' in row['states']]
        revisions = {word for row in local if row['role'] in TEXT_CUES
                     for word in values(row) if word.startswith('Revision ')}
        need(len(revisions) == 1 and draft_revision_time(next(iter(revisions)), revision)
             and not has_private_material(local), 'save-revision')
        need(time.monotonic() < deadline, 'save-revision')
        return
    raise CheckFailure('company-draft-save-pending')


def save_introduction(app, company, documents, target, words, revision):
    editor, review = (company, 'Write your introduction'), (company, 'Review your draft')
    prepared = prepare_introduction(app, company, documents)
    choose_cv(app, documents, target, initial='Choose a CV version', company=company)
    type_into(app, editor, 'Your introduction', words)
    press(app, editor, 'Review draft')

    def reviewed():
        branch = evidence(app, review, 'review', words, document_label(target), DESTINATION)
        need(not has_private_material(branch), 'review')

    reviewed()
    if revision == 1:
        press(app, review, 'Back to editing')
        field, _ = focus(app, editor, 'Your introduction', ENTRIES)
        need(field.get('raw_introduction') == words, 'review')
        choose_cv(app, documents, target, initial=document_label(target), company=company)
        press(app, editor, 'Review draft')
        reviewed()
    save_verified_draft(app, company, review, revision, prepared)
    press(app, (company, 'Draft result'), 'Back to company')


def inspect_history(app, company, documents, *, verify_history=None, observe=None):
    press(app, company, 'Saved drafts')
    history = (company, 'Saved drafts')
    branch = evidence(app, history, 'history', *INTRODUCTIONS)
    need(not has_private_material(branch), 'history')
    history_matches(snapshot(app), documents, company)
    if verify_history is not None:
        verify_history(app, company, documents, observe)
    press(app, history, 'Back to company')


def refresh_company_after_draft(app, company, *, before_return=nullcontext, arrival_visit=None, excluded_company=None):
    stage = 'company'
    label = 'Read saved company evidence'
    prepare_label = 'Prepare an open application'

    def closed_history(tree):
        need(not any(row['role'] in NAMED_REGIONS and row['name'] == 'Saved drafts'
                     and 'VISIBLE' in row['states'] for row in tree), stage)

    def company_anchors(tree):
        region = named_region(tree, company, stage, label=COMPANY_REGION)
        heading = only((row for row in tree if inside(row, region['path']) and row['role'] == 'heading'
                        and company in values(row) and 'VISIBLE' in row['states']), stage)
        return region, heading

    def same_company(tree):
        current = company_anchors(tree)
        need(anchor_bindings(current, stage) == owner, stage)
        if excluded_company is not None:
            need(not present(tree, excluded_company), stage)
        return current

    with before_return():
        with exact_inventory(app):
            action, before = focus(app, company, label)
        prior = application_anchors(before, company, stage)
        owner = anchor_bindings(prior[:2], stage)
        action_identity, _ = native_binding(action, stage)
        need(ENABLED | {'SHOWING', 'FOCUSED'} <= action['states']
             and inside(action, prior[0]['path']) and 'FOCUSED' not in prior[1]['states'], stage)
        closed_history(before)
        deadline = time.monotonic() + 15
        app.key('Return')
    while time.monotonic() < deadline:
        cues = destination_tree(app, visit=None, surface='company-refresh', deadline=deadline)
        current = same_company(cues)
        need(time.monotonic() < deadline, stage)
        if 'FOCUSED' in current[1]['states']:
            break
        time.sleep(.10)
    else:
        raise CheckFailure('company-draft-company')

    with exact_inventory(app):
        tree = snapshot(app)
    need(time.monotonic() < deadline, stage)
    region, heading, application, _ = application_anchors(tree, company, stage)
    need(anchor_bindings((region, heading), stage) == owner
         and VISIBLE | {'FOCUSED'} <= heading['states']
         and not any(row is not heading and row['role'] in (*BUTTONS, *ENTRIES, 'heading')
                     and 'FOCUSED' in row['states'] for row in tree), stage)
    closed_history(tree)
    if excluded_company is not None:
        need(not present(tree, excluded_company), stage)
    need(not any(row.get('identity') == action_identity or
                 row['role'] in BUTTONS and row['name'] == label and 'VISIBLE' in row['states']
                 for row in tree), stage)
    prepare = only((row for row in tree if row['role'] in BUTTONS and row['name'] == prepare_label
                    and 'VISIBLE' in row['states']), stage)
    need(inside(prepare, application['path']) and ENABLED <= prepare['states'], stage)
    branch = scope(tree, company, stage)
    need(all(present(branch, word) for word in (
        REASON, ORIGINAL_SOURCE_CONFIRMED, f'Saved company evidence refreshed for {company}.',
    )), stage)
    keyboard(app, stage=stage)
    need(time.monotonic() < deadline, stage)
    if arrival_visit is not None:
        await_destination(app, company, visit=arrival_visit, surface='company-detail',
                          deadline=deadline, verify_tree=same_company)


def write_drafts(app, documents, observe):
    validate_documents(documents)
    company = open_goal(app, visit='writer')
    evidence(app, company, 'company', REASON, visit='writer', surface='private-reason')
    observe(WRITE_STEPS[0])
    with exact_inventory(app):
        private_save(app, company)
        observe(WRITE_STEPS[1])
        discard_private_edit(app, company)
        observe(WRITE_STEPS[2])
    save_introduction(app, company, documents, documents[0], INTRODUCTIONS[0], 1)
    observe(WRITE_STEPS[3])
    refresh_company_after_draft(app, company)
    save_introduction(app, company, documents, documents[1], INTRODUCTIONS[1], 2)
    observe(WRITE_STEPS[4])
    inspect_history(app, company, documents)
    observe(WRITE_STEPS[5])


def read_drafts(app, documents, observe, *, verify_history=None):
    validate_documents(documents)
    company = open_goal(app, visit='reader')
    evidence(app, company, 'company', REASON, visit='reader', surface='private-reason')
    observe(READ_STEPS[0])
    inspect_history(app, company, documents, verify_history=verify_history, observe=observe)
    observe(READ_STEPS[1])
    with exact_inventory(app):
        panel = (company, 'Private note')
        press(app, panel, 'Open private note')
        opened_note_evidence(app, panel, 'note', NOTE)
        observe(READ_STEPS[2])
        press(app, panel, 'Close private note')
        press(app, company, 'Go back to the list')
        app._word_draft_company = None
        peer = open_company(app, PEER)
        evidence(app, peer, 'peer-channel', 'Application channel unknown')
        press(app, peer, 'Saved drafts')
        history = (peer, 'Saved drafts')
        branch = evidence(app, history, 'peer-history', 'No drafts saved for this company and goal.')
        need(not has_private_material(branch) and not any(present(branch, value) for value in INTRODUCTIONS), 'peer-content')
        press(app, history, 'Back to company')
        peer_note = (peer, 'Private note')
        press(app, peer_note, 'Open private note')
        opened_note_evidence(app, peer_note, 'peer-note', 'No private note saved.')
        observe(READ_STEPS[3])
