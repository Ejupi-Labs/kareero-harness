"""Bound the installed Campaign CV journey to the actual desktop and keyboard."""

from collections import deque, namedtuple
from contextlib import contextmanager, nullcontext
import re
import time

from installed_workspace_window import (WindowFailure, belongs, command, in_view, campaign_window_rows,
                                        campaign_ancestry, campaign_document_path, BUTTON_ROLES,
                                        CAMPAIGN_DOCUMENT_CHECKS, CAMPAIGN_SHORTLIST_CHECKS, MAX_NODES,
                                        POST_DRAFT_TREE_REASONS, WINDOW_ROLES, verify_initial_empty_today)
from installed_campaign_cv_records import GOAL, ROLE, FACTS, SOURCE_URL

VALUES = {'text', 'static', 'label', 'paragraph', 'section-text', 'heading', 'description term', 'term', 'definition'}
ENTRIES = ('entry', 'text', 'password text')
SELECTS = ('combo box',)
CHECKBOXES = ('check box', 'checkbox')
AVAILABLE = {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE'}
STRUCTURAL = {'application', 'frame', 'window', 'scroll pane', 'document web', 'document frame'}
FILENAME = 'CV variant.docx'
LANGUAGE = 'Document language (language code, for example en or fr-CH)'
MATERIAL_FORM = 'Choose what to include'
PACKET_INTRO = 'Choose saved documents for this opportunity. Preparing a packet does not share files or submit an application.'
PREPARE_MATERIAL = 'Prepare a document from confirmed facts'
DRAFT_ENTRY_REASONS = frozenset('campaign-draft-' + stage for stage in (
    'packet-control', 'packet-focus', 'material-arrival', 'form', 'review-action',
    'packet-tree', 'form-tree', 'review-tree', 'takeover-tree',
    'review-evidence', 'takeover', 'takeover-control', 'takeover-held', 'takeover-review',
    'takeover-position', 'takeover-focus', 'editor-arrival',
))
ARRIVAL_DETAILS = ('binding', 'registration', 'section', 'presentation', 'signal', 'owner', 'document',
                   'conflict', 'timeout', 'teardown', 'refused',
                   'no-signal-timeout', 'progress-timeout', 'presentation-timeout', 'read-timeout', 'position-timeout')
SAVE_STRUCTURE_DETAILS = ('editor', 'file-section', 'heading', 'children', 'recheck',
                          'editor-heading', 'file-heading', 'flat-count', 'invalid-child')
SAVE_CHILD_DETAILS = frozenset('children-' + detail for detail in (
    'count-invalid', 'count-read', 'count-changed', 'child-missing', 'child-read',
    'edge-stale', 'edge-read', 'role-invalid', 'role-read', 'state-invalid', 'state-read', 'presentation-read',
))
SAVE_HEADING_DETAILS = ('editor-heading', 'file-heading')
ORIGINAL_SAVE_REASONS = frozenset('campaign-draft-original-' + stage for stage in (
    'heading', 'opportunity', 'revision', 'facts', 'order', 'position',
    'review-control', 'review-focus', 'review-arrival', 'save-control', 'save-focus',
    'file-heading', 'file-name', 'file-version', 'file-length', 'file-inspect', 'file-evidence',
    *(f'{phase}-arrival-{detail}' for phase in ('review', 'save') for detail in ARRIVAL_DETAILS),
    *(f'save-arrival-{detail}' for detail in SAVE_STRUCTURE_DETAILS),
    *(f'save-arrival-{detail}' for detail in SAVE_CHILD_DETAILS),
))
LIVE_INSPECT_REASONS = frozenset('campaign-draft-original-inspect-' + stage for stage in (
    'control', 'focus', 'read', 'position', 'arrival-readiness', 'arrival-first-section', 'arrival-second-section',
    *(f'arrival-{detail}' for detail in ARRIVAL_DETAILS),
))
POST_DRAFT_REASONS = POST_DRAFT_TREE_REASONS | ORIGINAL_SAVE_REASONS
ID = r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}'
REVIEWED_FILE = 'Reviewed revision 1. File not yet saved.'
REVIEWED_SAVE = 'Save this document ' + REVIEWED_FILE
MATCHES = 'Text matches · 3 paragraphs. Page layout and CV approval require separate checks.'
CAPTION_ROLES = {'paragraph', 'section-text', 'static', 'text'}
CAPTION_REFUSALS = ('choice', 'description', 'relation', 'caption-projection', 'enclosing-view')
SHORTLIST_NAME = 'Campaign shortlist'
RANKED_LIST_NAME = 'Eligible vacancies in ranked order'
REGION_ROLES = {'landmark', 'region', 'section', 'panel'}
WORKSPACE_ROLES = {'section', 'panel', 'filler', 'group', 'grouping'}
LAYOUT_ROLES = WORKSPACE_ROLES | {'header', 'landmark'}
DOCUMENT_ROLES = {'document web', 'document frame'}
CaptionProof = namedtuple('CaptionProof', 'caption related leaf')


def index_nodes(tree):
    index = {row['id']: row for row in tree}
    require(len(index) == len(tree), 'campaign-tree')
    return index


class DraftEntryFailure(WindowFailure):
    def __init__(self, reason):
        self.reason = reason if reason in DRAFT_ENTRY_REASONS | ORIGINAL_SAVE_REASONS | LIVE_INSPECT_REASONS else 'window-identity'
        Exception.__init__(self, self.reason)


INPUT_TREE_STEPS = ('create', 'goal-title', 'goal-save', 'profile',
                    'fact-two-entry', 'fact-two-review', 'fact-two-save',
                    'fact-one-entry', 'fact-one-review', 'fact-one-save', 'today')
INPUT_TREE_GUARDS = frozenset({
    'acquisition', 'roots', 'traversal', 'forward-parent', 'embedding', 'attributes',
    'relations', 'selection', 'child-count', 'recheck-structure', 'recheck-focus',
    'recheck-state', 'recheck-content', 'recheck-relations', 'recheck-selection',
    'root-change', 'embedding-recheck', 'projection', 'ancestry', 'document', 'binding',
})
FACT_READBACK_STEPS = ('fact-two-readback', 'fact-one-readback')
FACT_REDRAW_PAUSE = .24
FACT_SESSION_ONLY = 'This fact was confirmed in this session. Other facts have not been refreshed.'
FACT_REFRESH_FAILED = 'Career profile could not be refreshed. Your saved work has not been changed.'
FACT_REFRESHING = 'Refreshing confirmed facts…'
FACT_READBACK_REFUSALS = (FACT_SESSION_ONLY, FACT_REFRESH_FAILED)
INPUT_TREE_REASONS = (frozenset(f'word-copy-input-{step}-{guard}'
                                for step in INPUT_TREE_STEPS for guard in INPUT_TREE_GUARDS
                                if step == 'create' or guard not in ('document', 'binding'))
                      | frozenset(f'word-copy-input-{step}-{guard}'
                                  for step in FACT_READBACK_STEPS for guard in (INPUT_TREE_GUARDS - {'document'}) | {'deadline'}))


class InputTreeFailure(WindowFailure):
    def __init__(self, step, guard):
        reason = f'word-copy-input-{step}-{guard}'
        self.reason = reason if reason in INPUT_TREE_REASONS else 'campaign-tree'
        self.identity_guard = None
        Exception.__init__(self, self.reason)


FIRST_COPY_TREE_STAGES = ('reader', 'details', 'panel', 'cancel-opener', 'cancel-result')
FIRST_COPY_TREE_GUARDS = ('acquisition', 'recheck', 'projection', 'ancestry', 'document',
                          'extra-window-hidden', 'extra-window-showing')
FIRST_COPY_TREE_REASONS = frozenset(f'word-copy-tree-{stage}-{guard}'
                                   for stage in FIRST_COPY_TREE_STAGES for guard in FIRST_COPY_TREE_GUARDS)


class FirstCopyTreeFailure(WindowFailure):
    def __init__(self, stage, guard):
        reason = f'word-copy-tree-{stage}-{guard}'
        self.reason = reason if reason in FIRST_COPY_TREE_REASONS else 'campaign-tree'
        self.identity_guard = None
        Exception.__init__(self, self.reason)


CONFIRMATION_TREE_GUARDS = frozenset(FIRST_COPY_TREE_GUARDS) | {
    'roots', 'traversal', 'forward-parent', 'embedding', 'attributes', 'relations', 'selection', 'child-count',
}
CONFIRMATION_DOCUMENT_GUARDS = frozenset({
    'initial-absent', 'initial-changed', 'ancestry-detached', 'ancestry-cycle',
    'ancestry-nested', 'ancestry-depth', 'final-changed',
}) | frozenset(f'{edge}-{guard}' for edge in ('before', 'after')
              for guard in ('role', 'visibility', 'parent', 'application', 'owner'))
CONFIRMATION_TIMEOUT_STAGES = (
    ('dispatch',), ('no-gain',), ('queued',), ('missing-source',), ('prior-confirmation',),
    ('state-unavailable', 'defunct', 'unfocused', 'invisible', 'not-showing'),
    ('text-unavailable', 'wording'), ('ancestry',),
)
CONFIRMATION_TERMINAL_SURFACES = frozenset({
    'opener-only', 'reader-pending', 'reader-retry', 'reader-unavailable',
    'reader-confirmed-unfocused', 'reader-confirmed-focused',
    'terminal-loop-before', 'terminal-removal', 'terminal-loop-after',
    'terminal-session', 'terminal-snapshot', 'terminal-owner',
    'terminal-opener-identity', 'terminal-opener-visibility', 'terminal-member',
    'terminal-heading', 'terminal-reader-owner', 'terminal-file-label',
    'terminal-feedback-identity', 'terminal-feedback-visibility', 'terminal-focus',
})
WORD_CONFIRMATION_REASONS = frozenset('word-copy-confirm-' + detail for detail in (
    'setup', 'event-timeout', 'owner', 'document', 'evidence', 'read-timeout', 'teardown',
)) | frozenset(
    'word-copy-confirm-event-timeout-' + reason
    for reason in CONFIRMATION_TERMINAL_SURFACES.union(*CONFIRMATION_TIMEOUT_STAGES)
) | frozenset(
    'word-copy-confirm-document-' + guard for guard in CONFIRMATION_DOCUMENT_GUARDS
) | frozenset(
    f'word-copy-confirm-{stage}-{guard}'
    for stage in ('read', 'navigation') for guard in CONFIRMATION_TREE_GUARDS
) | frozenset(
    f'word-copy-confirm-visibility-{boundary}-{surface}-{state}'
    for boundary in ('setup', 'dispatch', 'event') for surface in ('frame', 'document')
    for state in ('absent', 'defunct', 'not-visible', 'not-showing')
)


class WordConfirmationFailure(FirstCopyTreeFailure):
    def __init__(self, detail):
        reason = 'word-copy-confirm-' + detail
        self.reason = reason if reason in WORD_CONFIRMATION_REASONS else 'campaign-tree'
        self.identity_guard = None
        Exception.__init__(self, self.reason)


def first_copy_projection_guard(rows, owner, ancestry):
    windows = [row for row in rows if row['role'] in WINDOW_ROLES]
    if len(windows) > 1:
        main = [row for row in windows if row['pid'] == owner and row['native_role'] == row['role']
                and row['role'] in ('frame', 'window') and row['name'] == 'Kareero'
                and {'VISIBLE', 'SHOWING'} <= row['states']
                and (ancestry is None or row['id'] == ancestry[1][0])]
        if len(main) == 1:
            showing = {'SHOWING' in row['states'] for row in windows if row is not main[0]}
            if showing == {True}:
                return 'extra-window-showing'
            if showing == {False}:
                return 'extra-window-hidden'
    return 'projection'


def campaign_failure(reason):
    # These reasons belong to specific Campaign CV receipt checkpoints.
    if reason in DRAFT_ENTRY_REASONS | ORIGINAL_SAVE_REASONS | LIVE_INSPECT_REASONS:
        return DraftEntryFailure(reason)
    return WindowFailure(reason)


def require(condition, reason):
    if not condition:
        raise campaign_failure(reason)


def ancestors(index, row):
    result = []
    parent = row['parent']
    while parent is not None:
        require(parent in index and parent not in result and len(result) <= 55, 'campaign-tree')
        result.append(parent)
        parent = index[parent]['parent']
    return result


def children(tree, owner):
    index = index_nodes(tree)
    return [row for row in tree if owner['id'] in ancestors(index, row)]


def values(row):
    return {value for value in (row['name'], row['text']) if value}


def leaf_projection(tree, expected, reason, roles=VALUES, *, within=None):
    index = index_nodes(tree)
    candidates = [row for row in (tree if within is None else within) if row['role'] in roles and values(row) == {expected}
                  and 'VISIBLE' in row['states'] and 'EDITABLE' not in row['states'] and
                  not any('EDITABLE' in index[parent]['states'] for parent in ancestors(index, row))]
    require(bool(candidates), reason)
    require(all(parent['id'] in ancestors(index, child) for parent, child in zip(candidates, candidates[1:])), reason)
    return next((row for row in reversed(candidates) if row['rect'] and min(row['rect'][2:]) > 0), candidates[-1])


def unique(rows, reason):
    require(len(rows) == 1, reason)
    return rows[0]


def focus_leaf(tree):
    index = index_nodes(tree)
    focused = [row for row in tree if 'FOCUSED' in row['states']]
    if not focused:
        return None
    leaves = [row for row in focused if not any(row['id'] in ancestors(index, other) for other in focused)]
    leaf = unique(leaves, 'campaign-focus')
    require(all(row == leaf or (row['id'] in ancestors(index, leaf) and row['role'] in STRUCTURAL)
                for row in focused), 'campaign-focus')
    require('DEFUNCT' not in leaf['states'], 'campaign-focus')
    return leaf


def named_input(tree, name, roles):
    index = index_nodes(tree)
    result = []
    for row in tree:
        if row['role'] not in roles or 'VISIBLE' not in row['states']:
            continue
        if row['role'] in ENTRIES and 'EDITABLE' not in row['states']:
            continue
        labels = [index[target] for target in row['label_ids'] if target in index]
        matching = [label for label in labels if values(label) == {name}]
        if row['name'] != name and not matching:
            continue
        require(row['name'] == name and len(labels) == len(row['label_ids']) == len(matching) == 1
                and 'VISIBLE' in matching[0]['states'], 'campaign-control')
        result.append(row)
    require(len(result) <= 1, 'campaign-control')
    return result


def named_buttons(tree, name):
    result = [row for row in tree if row['role'] in BUTTON_ROLES and row['name'] == name
              and 'VISIBLE' in row['states']]
    require(len(result) <= 1, 'campaign-control')
    return result


def form_context(tree, control, title):
    """The refreshed control must occupy the same identified form position."""
    reason = 'campaign-input'
    index = index_nodes(tree)
    heading = leaf_projection(tree, title, reason, {'heading'})
    owner = heading['parent']
    require(owner is not None and owner in ancestors(index, control), reason)
    for label in control['label_ids']:
        require(label in index and owner in ancestors(index, index[label]), reason)
    def path(row):
        return tuple((index[key]['role'], index[key]['position']) for key in reversed([row['id'], *ancestors(index, row)]))
    # Native handles can be replaced by a deliberate form change. The exact
    # form heading, its forward path and the chosen control's position still
    # have to match the fresh tree and independently related label.
    return path(heading), path(control)


def selected_values(tree, row):
    options = [item for item in children(tree, row) if 'SELECTED' in item['states']]
    return row.get('selection', set()) | {value for option in options for value in values(option)}


def observed_option(tree, row, expected):
    reported = selected_values(tree, row)
    require(not reported or reported == {expected}, 'campaign-input')
    return row['text'] == expected or reported == {expected}


def nearest_item(tree, row, reason='campaign-publication'):
    index = index_nodes(tree)
    for key in ancestors(index, row):
        if index[key]['role'] == 'list item':
            return index[key]
    raise WindowFailure(reason)


def paragraph_groups(tree, owner, expected):
    reason = 'campaign-comparison'
    index = index_nodes(tree)
    owned = children(tree, owner)
    items = [row for row in owned if row['role'] == 'list item']
    require(len(items) == len(expected) and all('VISIBLE' in row['states'] and 'EDITABLE' not in row['states'] for row in items)
            and all(not any(other['id'] in ancestors(index, row) for other in items) for row in items), reason)
    require(all(row in items or any(item['id'] in ancestors(index, row) for item in items)
                or (not values(row) and any(row['id'] in ancestors(index, item) for item in items)) for row in owned), reason)
    result = []
    for position, (item, (words, caption)) in enumerate(zip(items, expected), 1):
        rows = children(tree, item)
        require(not any(row['role'] in (*BUTTON_ROLES, *CHECKBOXES, 'entry') or 'EDITABLE' in row['states'] for row in rows), reason)
        word = leaf_projection(tree, words, reason, within=rows)
        attribution = leaf_projection(tree, caption, reason, within=rows)
        require(rows.index(word) < rows.index(attribution) and word['id'] not in ancestors(index, attribution)
                and attribution['id'] not in ancestors(index, word), reason)
        markers = []
        for row in rows:
            value = values(row)
            if row['role'] in ('list marker', 'list item marker') or (row['role'] in ('text', 'static') and value == {f'{position}.'}):
                require(value in ({f'{position}.'}, {str(position)}) and row['parent'] == item['id']
                        and rows.index(row) < rows.index(word) and not children(tree, row), reason)
                markers.append(row)
            elif row['role'] == 'text' and row['text'] == f'{position}. ':
                pid = item.get('pid')
                require(rows == [row, word, attribution] and row['name'] == ''
                        and item['native_role'] == 'list item' and item['actual_parent'] == item['parent']
                        and item.get('child_count') == 3 and pid is not None
                        and all(leaf['role'] == leaf['native_role'] == role
                                and leaf['parent'] == leaf['actual_parent'] == item['id']
                                and leaf['position'] == offset and leaf.get('child_count') == 0
                                and leaf.get('pid') == pid and visible_readonly(leaf)
                                and not leaf['states'] & {'FOCUSABLE', 'FOCUSED'}
                                for offset, (leaf, role) in enumerate(zip(rows, ('text', 'paragraph', 'paragraph')))),
                        reason)
                markers.append(row)
            elif row['role'] in VALUES and value:
                require(value in ({words}, {caption}), reason)
            elif value and not children(tree, row):
                require(False, reason)
        require(len(markers) <= 1, reason)
        result.append([word, attribution])
    return result


def action_label(action, version):
    return f'{action} · {FILENAME} · Version {version}'


def file_confirmation(version):
    return f'File confirmed · {FILENAME} · Version {version}. This check verifies the file only.'


def scoped_after(tree, heading, reason):
    title = leaf_projection(tree, heading, reason, {'heading'})
    # The heading's parent denotes the same section. Descriptions after it
    # are considered only in that section until the next heading.
    index = index_nodes(tree)
    anchor = title['parent']
    result = []
    for row in tree[tree.index(title) + 1:]:
        if anchor not in ancestors(index, row):
            break
        if row['role'] == 'heading':
            break
        result.append(row)
    return title, result


def native_detail_pairs(tree, title, rows, pairs, version, reason):
    receipt, _ = saved_receipt_scope(tree, version, reason)
    index = index_nodes(tree)
    owner = unique([row for row in rows if row['native_role'] == 'description list'], reason)

    def native_children(parent):
        direct = [row for row in rows if row['parent'] == parent['id']]
        require(parent['child_count'] == len(direct)
                and all(row['actual_parent'] == parent['id'] and row['position'] == position
                        and row['pid'] == receipt['pid'] and row['role'] == row['native_role']
                        and visible_readonly(row) for position, row in enumerate(direct)), reason)
        return direct

    for row in (title, owner):
        path = ancestors(index, row)
        require(receipt['id'] in path, reason)
        for node in [row, *(index[key] for key in path[:path.index(receipt['id'])])]:
            parent = index[node['parent']]
            require(node['actual_parent'] == parent['id'] and node['pid'] == receipt['pid']
                    and node['role'] == node['native_role'] and visible_readonly(node)
                    and 0 <= node['position'] < parent['child_count'], reason)

    direct = native_children(owner)
    output = []
    offset = 0
    for label, expected in pairs:
        require(offset < len(direct), reason)
        if direct[offset]['native_role'] == 'description term':
            pair = direct[offset:offset + 2]
            offset += 2
        else:
            require(direct[offset]['native_role'] in LAYOUT_ROLES, reason)
            pair = native_children(direct[offset])
            offset += 1
        require([node['native_role'] for node in pair] == ['description term', 'description value']
                and values(pair[0]) == {label} and values(pair[1]) == {expected}, reason)
        output.append(pair)
    inventory = [row for row in rows if row['native_role'] in ('description term', 'description value')]
    require(offset == len(direct) and inventory == [row for pair in output for row in pair], reason)
    return output


def detail_pairs(tree, heading, pairs, reason, *, version):
    title, rows = scoped_after(tree, heading, reason)
    # Native values belong only to the two definition lists in the bound receipt.
    if any(row['native_role'] == 'description value' for row in rows):
        require(heading in ('Confirmed file details', 'Text sources'), reason)
        return native_detail_pairs(tree, title, rows, pairs, version, reason)
    names = {name for name, _ in pairs}
    terms = [row for row in rows if row['role'] in VALUES and len(values(row)) == 1 and next(iter(values(row))) in names]
    index = index_nodes(tree)
    terms = [row for row in terms if not any(other['id'] in ancestors(index, row) for other in terms)]
    require([next(iter(values(row))) for row in terms] == [name for name, _ in pairs], reason)
    output = []
    for number, (term, (label, expected)) in enumerate(zip(terms, pairs)):
        start = rows.index(term) + 1
        end = rows.index(terms[number + 1]) if number + 1 < len(terms) else len(rows)
        section = rows[start:end]
        value = leaf_projection(tree, expected, reason, within=section)
        require(value in section, reason)
        output.append([term, value])
    return output


def control_binding(tree, control):
    index = index_nodes(tree)
    path = (control['id'], *ancestors(index, control))
    return tuple((key, index[key]['pid'], index[key]['native_role'],
                  index[key]['actual_parent'], index[key]['position']) for key in path)


ARRIVAL_EVENTS = ('object:children-changed:add', 'object:state-changed:focused', 'object:state-changed:showing')
MAX_ARRIVAL_EVENTS = 192
MAX_PRESENTED_NODES = 224
SAVE_QUIET = .12
SAVE_COALESCING_LIMIT = .40
PRESENTED_BRANCHES = WORKSPACE_ROLES | {'list', 'list item', 'landmark', 'region', 'article', 'form'}
PRESENTED_TEXT = VALUES | {'section', 'status', 'status bar'}
PRESENTED_ROLES = PRESENTED_TEXT | PRESENTED_BRANCHES | set(BUTTON_ROLES)
SAVED_GROUP_ROLES = {'group', 'grouping', 'panel', 'section'}
RECEIPT_GROUP_ROLES = {'group', 'grouping', 'panel'}
ARRIVAL_PROGRESS = {'review': 'Reviewing the retained CV file…', 'save': 'Saving the CV file…'}
ARRIVAL_REFUSALS = {
    'review': {
        'This CV file could not be reviewed. Try again.',
        'The saved CV changed. Refresh the draft to review its current file.',
        'The saved file could not be verified. Refresh the saved CV draft to review its file.',
    },
    'save': {
        'This file save is unconfirmed. Check this file save for its receipt.',
        'The saved CV changed before this file could be saved. Refresh the draft to review its current file.',
    },
}
VERSION_PRESENTATION = re.compile('Saved file version (' + ID + ')')
SAVED_GROUP_PRESENTATION = re.compile(
    re.escape(FILENAME) + r'\s+Saved file version (' + ID + r')\s+Revision 1 · [1-9][0-9]{0,8} bytes')
INSPECT_PRESENTATION = re.compile(r'Inspect exported CV · ' + re.escape(FILENAME) + r' · Version (' + ID + ')')


def controls_in_file_branch(role, name):
    """Distinguish control paths, evidence-only paths and unrelated branches."""
    if role in WORKSPACE_ROLES and not name:
        return True
    if role in SAVED_GROUP_ROLES and SAVED_GROUP_PRESENTATION.fullmatch(name):
        return False
    if role in PRESENTED_TEXT - WORKSPACE_ROLES - {'heading'}:
        return False
    return None


def file_section_owner(role, name):
    return controls_in_file_branch(role, name) is True or (
        name == 'CV file' and role in REGION_ROLES | WORKSPACE_ROLES)


def original_file_scope(tree, reason, *, receipt_version=None):
    def heading(title):
        return unique([row for row in tree if row['native_role'] == 'heading' and values(row) == {title}
                       and 'VISIBLE' in row['states'] and 'EDITABLE' not in row['states']], reason)

    editor, file = [heading(title) for title in ('Campaign CV draft', 'CV file')]
    index = index_nodes(tree)
    owner = index.get(file['parent'])
    require(owner is not None and editor['parent'] is not None and tree.index(editor) < tree.index(file)
            and (editor['parent'] == owner['id']
                 or editor['parent'] == owner['parent']
                 and file_section_owner(owner['native_role'], owner['name'])), reason)
    rows = []
    branches = {owner['id']: True}
    for row in tree[tree.index(file) + 1:]:
        lineage = ancestors(index, row)
        if owner['id'] not in lineage:
            break
        controls = branches.get(row['parent'])
        if controls is None:
            continue
        role = row['native_role']
        if role == 'heading':
            break
        if controls or role not in BUTTON_ROLES:
            rows.append(row)
        branch_controls = controls_in_file_branch(role, row['name'])
        if receipt_version is not None and row['parent'] == owner['id'] and receipt_group(role, row['name'], receipt_version):
            branch_controls = True
        if branch_controls is not None:
            branches[row['id']] = controls and branch_controls
    return editor, file, rows


def receipt_group(role, name, version):
    return role in RECEIPT_GROUP_ROLES and name == action_label('Saved Word file', version)


def saved_receipt_scope(tree, version, reason):
    _, heading, rows = original_file_scope(tree, reason, receipt_version=version)
    index = index_nodes(tree)
    owner = index[heading['parent']]
    label = action_label('Saved Word file', version)
    group = unique([row for row in tree if row['name'] == label
                    and owner['id'] in ancestors(index, row)], reason)
    pid = owner.get('pid')
    require(group in rows and receipt_group(group['native_role'], group['name'], version)
            and group['parent'] == group['actual_parent'] == owner['id']
            and type(pid) is int and pid > 0 and group.get('pid') == heading.get('pid') == pid
            and 'VISIBLE' in group['states'], reason)
    return group, [row for row in rows if group['id'] in ancestors(index, row)]


def receipt_child(node, receipt):
    return node['parent'] == node['actual_parent'] == receipt['id'] and node.get('pid') == receipt.get('pid')


def match_file_presentation(stage, role, name, text, ready):
    if stage == 'review':
        return ('save-button', None) if role in BUTTON_ROLES and name == REVIEWED_SAVE and ready else None
    for kind, roles, pattern, value in (
            ('file-group', SAVED_GROUP_ROLES, SAVED_GROUP_PRESENTATION, name),
            ('file-version', VALUES | {'section'}, VERSION_PRESENTATION, name or text),
            ('inspect-button', BUTTON_ROLES, INSPECT_PRESENTATION, name)):
        if role in roles and value and (match := pattern.fullmatch(value)):
            return kind, match[1]
    return None


def arrival_reason(stage, detail):
    return 'campaign-draft-original-' + stage + '-arrival-' + detail


def native_arrival_api():
    # pyatspi supplies Accessible aliases. The native listener exposes
    # registration and teardown outcomes that its wrapper does not return.
    import pyatspi as at
    from gi.repository import Atspi, GLib, GObject
    return Atspi, GLib.MainContext.default(), at, GObject.Value


class SaveArrivalSchedule:
    # Each burst shares a small budget within the original arrival deadline.
    def __init__(self):
        self.remaining = SAVE_COALESCING_LIMIT
        self.started = None
        self.ready_at = None

    def delay(self, now, changed):
        if changed and self.remaining > 0:
            if self.started is None:
                self.started = now
            self.ready_at = min(now + SAVE_QUIET, self.started + self.remaining)
        if self.started is None:
            return 0
        if now < self.ready_at:
            return self.ready_at - now
        self.remaining = max(0, self.remaining - (self.ready_at - self.started))
        self.started = None
        return 0


class DraftArrival:
    def __init__(self, journey, tree, chosen, stage, *, receipt_version=None):
        require(stage in ('review', 'save', 'inspect'), 'campaign-input')
        self.journey, self.stage, self.chosen = journey, stage, chosen
        self.deadline = time.monotonic() + 15
        path = campaign_document_path(tree)
        self.need(path is not None and path == journey.starting_document_path, 'document')
        self.document_path = path
        self.document, self.pid, self.document_role, *_ = path[0]
        self.owner = journey.app.process.pid
        self.old = {row['id'] for row in tree}
        index = index_nodes(tree)
        editor_title, file_title, rows = original_file_scope(tree, arrival_reason(stage, 'binding'),
                                                            receipt_version=receipt_version)
        editor, file = [index[heading['parent']] for heading in (editor_title, file_title)]
        self.need(chosen in rows and editor['native_role'] in PRESENTED_BRANCHES | DOCUMENT_ROLES
                  and (editor == file or file['native_role'] in PRESENTED_BRANCHES), 'binding')
        self.editor_path = self.projected_path(index, self.document, editor)
        self.file_slot = None if editor == file else self.projected_path(index, editor['id'], file)[0]
        self.file_owner_name = file['name']
        self.editor_title = self.projected_path(index, editor['id'], editor_title)[0]
        self.file_title = self.projected_path(index, file['id'], file_title)[0]
        self.action_path = self.projected_path(index, file['id'], chosen)
        self.prior = {}
        for row in rows:
            state = row['states']
            role = row['native_role']
            if role in PRESENTED_ROLES:
                path = self.projected_path(index, file['id'], row)
                match = None
                if {'VISIBLE', 'SHOWING'} <= state:
                    match = match_file_presentation(stage, role, row['name'],
                                                    row['text'] if row['child_count'] == 0 else None,
                                                    AVAILABLE <= state)
                self.prior[row['id']] = (self.relative_path(path, self.file_title[0]), match)
        self.queue = deque()
        self.registered = []
        self.listener = None
        self.armed = False
        self.overflow = False
        self.presentation_timeout = 'no-signal-timeout'
        self.save_notified = set()

    def need(self, condition, detail):
        require(condition, arrival_reason(self.stage, detail))

    def budget(self, detail):
        self.need(time.monotonic() < self.deadline, detail)

    @staticmethod
    def relative_path(path, title_position):
        return tuple((position - title_position if not offset else position, role, node)
                     for offset, (position, _, role, node) in enumerate(path))

    def projected_path(self, index, root, leaf):
        path = []
        row = leaf
        while row['id'] != root:
            parent = index.get(row['parent'])
            self.need(len(path) < 55 and parent is not None and row['actual_parent'] == parent['id']
                      and row['pid'] == self.pid and 0 <= row['position'] < parent['child_count'], 'binding')
            path.append((row['position'], parent['child_count'], row['native_role'], row['id']))
            row = parent
        return tuple(reversed(path))

    def child_read_detail(self, detail, failure):
        if self.stage == 'save' and detail == 'children':
            return 'children-' + failure
        return detail

    def child_read(self, detail, failure):
        if self.stage == 'save' and detail == 'children':
            return self.structure_read('children-' + failure)
        return nullcontext()

    def native_count(self, node, detail='signal'):
        with self.child_read(detail, 'count-read'):
            count = node.childCount
        self.need(type(count) is int and 0 <= count <= MAX_NODES,
                  self.child_read_detail(detail, 'count-invalid') if detail in SAVE_STRUCTURE_DETAILS else 'signal')
        return count

    def native_child(self, parent, position, count, detail='document', *, flat=False, observe_count=None):
        self.budget(self.presentation_timeout)
        child_detail = 'invalid-child' if flat else detail
        with self.structure_read(child_detail):
            self.need(0 <= position < count, child_detail)
            with self.child_read(child_detail, 'child-read'):
                node = parent.getChildAtIndex(position)
            if flat:
                self.check_flat_count(parent, count)
            self.need(isinstance(node, self.atspi.Accessible), self.child_read_detail(child_detail, 'child-missing'))
            with self.child_read(child_detail, 'child-read'):
                node.clear_cache()
            with self.child_read(child_detail, 'edge-read'):
                self.need(node.get_parent() == parent and node.get_index_in_parent() == position,
                          self.child_read_detail(child_detail, 'edge-stale'))
            if flat:
                self.presented_state(node, child_detail)
                self.check_flat_count(parent, count)
            else:
                current_count = self.native_count(parent, detail)
                if observe_count is None:
                    self.need(current_count == count, self.child_read_detail(detail, 'count-changed'))
                else:
                    observe_count(current_count)
            self.worker_owns(node)
        return node

    def flat_count(self, parent):
        with self.structure_read('flat-count'):
            return self.native_count(parent, 'flat-count')

    def check_flat_count(self, parent, expected):
        self.need(self.flat_count(parent) == expected, 'flat-count')

    def structure_detail(self, before, detail, confirming=False):
        if before:
            return 'binding'
        if self.stage != 'save':
            return 'section'
        return 'recheck' if confirming and detail not in SAVE_HEADING_DETAILS else detail

    @contextmanager
    def structure_read(self, detail):
        try:
            yield
        except WindowFailure:
            raise
        except Exception:
            if detail not in SAVE_STRUCTURE_DETAILS and not (self.stage == 'save' and detail in SAVE_CHILD_DETAILS):
                raise
            raise campaign_failure(arrival_reason(self.stage, detail)) from None

    def at_slot(self, parent, slot, before, detail, *, final=False, replace=False):
        position, expected_count, role, original = slot
        count = self.native_count(parent, detail)
        self.need(not before or count == expected_count, detail)
        node = self.native_child(parent, count - 1 if final else position, count, detail)
        self.need(node.getRoleName() == role and (node == original or replace and not before), detail)
        return node

    def heading_text(self, node, detail):
        if not self.has_states(self.presented_state(node, detail), ('VISIBLE',)):
            return None
        name = node.name
        self.need(name is None or isinstance(name, str) and len(name) <= 4096, detail)
        text = self.presented_text(node, detail, complete=True)
        self.need(not name or not text or name == text, detail)
        return name or text

    def heading_matches(self, node, title, detail='signal'):
        return self.heading_text(node, detail) == title

    def at_heading(self, parent, slot, title, before, detail):
        node = self.at_slot(parent, slot, before, detail, replace=self.stage != 'inspect')
        self.need(self.heading_matches(node, title, detail), detail)
        return node

    def current_editor(self, before=False, confirming=False):
        editor = self.document
        replace = self.stage != 'inspect'
        editor_detail = self.structure_detail(before, 'editor', confirming)
        with self.structure_read(editor_detail):
            for offset, slot in enumerate(self.editor_path, start=1):
                editor = self.at_slot(editor, slot, before, editor_detail,
                                      replace=replace and offset == len(self.editor_path))
        return editor

    def current_file_owner(self, editor, before=False, confirming=False):
        if self.file_slot is None:
            return editor
        replace = self.stage != 'inspect'
        detail = self.structure_detail(before, 'file-section', confirming)
        with self.structure_read(detail):
            position, count, _, _ = self.file_slot
            # Announcements can change sibling positions before the final file section.
            file = self.at_slot(editor, self.file_slot, before, detail,
                                final=replace and position == count - 1, replace=replace)
            name = file.name or ''
            self.need(name == self.file_owner_name and file_section_owner(file.getRoleName(), name), detail)
        return file

    def flat_file_heading(self, editor, detail, *, pending=False):
        # With no separate file owner, find the heading among the editor's
        # positively bound siblings. A pending probe needs only that opening edge.
        flat = self.stage == 'save'
        count_detail = 'flat-count' if flat else detail
        child_detail = 'invalid-child' if flat else detail
        count = self.flat_count(editor) if flat else self.native_count(editor, detail)
        start = self.editor_title[0] + 1
        self.need(0 <= count - start <= MAX_PRESENTED_NODES, count_detail)
        title = None
        title_position = None
        for position in range(start, count):
            child = self.native_child(editor, position, count, detail, flat=flat)
            with self.structure_read(child_detail):
                role = child.getRoleName()
                self.need(isinstance(role, str) and role and role not in DOCUMENT_ROLES, child_detail)
            text = self.heading_text(child, detail) if role == 'heading' else None
            if flat:
                self.check_flat_count(editor, count)
            self.need(text != 'Campaign CV draft', 'editor-heading' if flat else detail)
            if text == 'CV file':
                self.need(title is None, detail)
                title, title_position = child, position
                if pending:
                    break
        self.need(pending or title is not None, detail)
        return title, title_position, count

    def current_file(self, *, before=False, confirming=False):
        editor = self.current_editor(before, confirming)
        editor_heading = self.structure_detail(before, 'editor-heading', confirming)
        with self.structure_read(editor_heading):
            self.at_heading(editor, self.editor_title, 'Campaign CV draft', before, editor_heading)
        file = self.current_file_owner(editor, before, confirming)
        file_heading = self.structure_detail(before, 'file-heading', confirming)
        with self.structure_read(file_heading):
            if self.file_slot is not None or before or self.stage == 'inspect':
                title = self.at_heading(file, self.file_title, 'CV file', before, file_heading)
            else:
                title, _, _ = self.flat_file_heading(file, file_heading)
                if self.stage == 'save':
                    self.need(self.current_editor(confirming=confirming) == editor, 'invalid-child')
        return editor, file, title

    def current_registration(self):
        self.document.clear_cache()
        self.need(self.document.getRoleName() == self.document_role, 'document')
        self.need(self.document.get_process_id() == self.pid and belongs(self.pid, self.owner)
                  and self.application.get_process_id() == self.application_pid
                  and belongs(self.application_pid, self.owner), 'owner')
        self.need(self.registered_application(self.document) == self.application, 'registration')
        # Include the existing WebKit bridge's projected forward edge and its
        # distinct returned parent in the unchanged path to the window.
        for node, pid, role, forward, parent, position in reversed(self.document_path):
            node.clear_cache()
            self.need(node.get_process_id() == pid, 'owner')
            self.need(node.getRoleName() == role, 'document')
            if forward is not None:
                self.need(parent is not None and node.get_parent() == parent and node.get_index_in_parent() == position
                          and 0 <= position < self.native_count(forward)
                          and forward.getChildAtIndex(position) == node, 'document')

    def receive(self, event, _):
        if not self.armed:
            return
        if len(self.queue) >= MAX_ARRIVAL_EVENTS:
            self.overflow = True
            return
        try:
            raw_kind = getattr(event, 'rawType', None)
            kind = ':'.join(str(event.type if raw_kind is None else raw_kind).split(':')[:3])
            if kind in ARRIVAL_EVENTS and (kind == ARRIVAL_EVENTS[0] or event.detail1 == 1):
                child = event.any_data if kind == ARRIVAL_EVENTS[0] else None
                if isinstance(child, self.value_type):
                    child = child.get_value()
                self.queue.append((kind, event.source, child))
        except Exception:
            self.overflow = True

    def dispatch(self, timeout):
        for _ in range(MAX_ARRIVAL_EVENTS):
            self.budget(timeout)
            if not self.context.pending():
                return
            self.context.iteration(False)
        self.need(not self.context.pending(), 'signal')

    def start(self):
        try:
            self.atspi, self.context, self.at, self.value_type = native_arrival_api()
            self.application = self.registered_application(self.document)
            self.need(self.application is not None and self.application.getRoleName() == 'application', 'registration')
            self.application_pid = self.application.get_process_id()
            self.current_registration()
            self.listener = self.atspi.EventListener.new(self.receive, None)
            self.need(self.listener is not None, 'registration')
            for kind in ARRIVAL_EVENTS:
                self.budget('registration')
                self.registered.append(kind)
                if not self.listener.register_with_app(kind, None, self.application):
                    self.registered.pop()
                    self.need(False, 'registration')
            self.dispatch('registration')  # Discard everything from before the physical input.
        except WindowFailure:
            raise
        except Exception:
            raise campaign_failure(arrival_reason(self.stage, 'registration')) from None
        node = self.chosen['id']
        try:
            self.current_registration()
            _, file, title = self.current_file(before=True)
            action = file
            for slot in self.action_path:
                action = self.at_slot(action, slot, True, 'binding')
            self.earlier = self.inspect_file(file, title, before=True)
            expected = self.relative_path(self.action_path, self.file_title[0])
            self.need(node in self.earlier and self.earlier[node][0] == expected, 'binding')
        except WindowFailure:
            raise
        except Exception:
            raise campaign_failure(arrival_reason(self.stage, 'binding')) from None
        reason = 'campaign-draft-original-' + self.stage + '-focus'
        try:
            node.clear_cache()
            self.worker_owns(node)
            state = node.getState()
            require(node == action and self.inside_document(node) and node.getRoleName() == self.chosen['native_role']
                    and node.name == self.chosen['name']
                    and all(state.contains(getattr(self.at, 'STATE_' + flag)) for flag in AVAILABLE | {'FOCUSED'})
                    and not state.contains(self.at.STATE_DEFUNCT), reason)
        except WindowFailure:
            raise
        except Exception:
            raise campaign_failure(reason) from None
        self.budget('registration')
        self.armed = True

    def inside_document(self, node):
        seen = set()
        for _ in range(56):
            if node is None:
                return False
            if node == self.document:
                return True
            self.need(node not in seen and node.getRoleName() not in DOCUMENT_ROLES, 'document')
            seen.add(node)
            node = node.get_parent()
        self.need(False, 'document')

    def registered_application(self, node):
        try:
            return node.getApplication()
        except Exception:
            raise campaign_failure(arrival_reason(self.stage, 'registration')) from None

    def worker_owns(self, node):
        self.need(node.get_process_id() == self.pid, 'owner')
        self.need(self.registered_application(node) == self.application, 'registration')

    def presented_state(self, node, detail='signal'):
        with self.child_read(detail, 'state-read'):
            state = node.getState()
            self.need(state is not None and not state.contains(self.at.STATE_DEFUNCT),
                      self.child_read_detail(detail, 'state-invalid') if detail in SAVE_STRUCTURE_DETAILS else 'signal')
        return state

    def has_states(self, state, flags, detail='signal'):
        with self.child_read(detail, 'state-read'):
            return all(state.contains(getattr(self.at, 'STATE_' + flag)) for flag in flags)

    def presented_text(self, node, detail='signal', *, complete=False):
        try:
            text = node.queryText()
        except NotImplementedError:
            return None
        count = text.characterCount
        self.need(type(count) is int and 0 <= count <= 4096, detail)
        value = text.getText(0, count) if count else ''
        self.need(isinstance(value, str) and len(value) <= 4096, detail)
        if complete:
            after = text.characterCount
            self.need(type(after) is int and after == count == len(value), detail)
        return value

    def presentation(self, node, role, state, *, before, detail='signal'):
        if not self.has_states(state, ('VISIBLE', 'SHOWING'), detail):
            return None
        name = node.name or ''
        self.need(isinstance(name, str) and len(name) <= 4096, 'signal')
        text = None
        if role in PRESENTED_TEXT:
            text = name or (self.presented_text(node) if self.native_count(node) == 0 else None)
            if not before:
                self.need(text not in ARRIVAL_REFUSALS[self.stage], 'refused')
                if text == ARRIVAL_PROGRESS[self.stage] and self.presentation_timeout == 'no-signal-timeout':
                    self.presentation_timeout = 'progress-timeout'
        match = match_file_presentation(self.stage, role, name, text, self.has_states(state, AVAILABLE, detail))
        prefixes = (('Save this document',) if self.stage == 'review'
                    else (FILENAME + ' ', 'Saved file version ', 'Inspect exported CV · '))
        if not before and match is None and name.startswith(prefixes):
            self.presentation_timeout = 'presentation-timeout'
        return match

    def event_target(self, source, child, kind):
        self.need(isinstance(source, self.atspi.Accessible), 'signal')
        if self.stage == 'save':
            source.clear_cache()
        if not self.inside_document(source):
            self.need(self.stage != 'save' or source not in self.save_notified, 'document')
            return
        self.worker_owns(source)
        if self.stage == 'save':
            self.presented_state(source)
            self.save_notified.add(source)
        if kind == ARRIVAL_EVENTS[0]:
            self.need(isinstance(child, self.atspi.Accessible), 'document')
            child.clear_cache()
            self.need(self.native_child(source, child.get_index_in_parent(), self.native_count(source)) == child,
                      'document')
            self.need(child.getRoleName() not in DOCUMENT_ROLES, 'document')
            if self.stage == 'save':
                self.presented_state(child)
                self.save_notified.add(child)
            return child
        if source != self.document:
            return source

    def reject_reported_failure(self, editor, target):
        # A named editor status may be notified just outside CV file. It can
        # stop the visit, but only the bound file section can prove arrival.
        if target is None or target in self.old or target.get_parent() != editor:
            return
        role = target.getRoleName()
        if role in PRESENTED_TEXT and self.has_states(self.presented_state(target), ('VISIBLE', 'SHOWING')):
            text = target.name or (self.presented_text(target) if self.native_count(target) == 0 else None)
            self.need(text not in ARRIVAL_REFUSALS[self.stage], 'refused')

    def flat_file_notification(self, editor, wrappers, target):
        # The file heading can be an editor sibling of the anonymous feedback
        # wrapper. Follow the notification's own path and locate only its
        # preceding heading, without inspecting any sibling's descendants.
        branches = [controls_in_file_branch(node.getRoleName(), node.name or '') for node in wrappers]
        if None in branches or target.getRoleName() in BUTTON_ROLES and not all(branches):
            return False
        start = self.editor_title[0] + 1
        position = (wrappers[0] if wrappers else target).get_index_in_parent()
        count = self.flat_count(editor)
        self.need(0 <= position < count, 'invalid-child')
        self.need(position - start <= MAX_PRESENTED_NODES, 'flat-count')
        with self.structure_read('file-heading'):
            for sibling in range(position - 1, start - 1, -1):
                node = self.native_child(editor, sibling, count, flat=True)
                with self.structure_read('invalid-child'):
                    role = node.getRoleName()
                    self.need(isinstance(role, str) and role and role not in DOCUMENT_ROLES, 'invalid-child')
                if role == 'heading':
                    matches = self.heading_matches(node, 'CV file', 'file-heading')
                    self.check_flat_count(editor, count)
                    if not matches:
                        return False
                    break
            else:
                self.check_flat_count(editor, count)
                return False
        parent = editor
        for offset, node in enumerate((*wrappers, target)):
            siblings = count if not offset else self.native_count(parent)
            self.need(self.native_child(parent, node.get_index_in_parent(), siblings, flat=not offset) == node,
                      'invalid-child')
            parent = node
        self.check_flat_count(editor, count)
        self.need(self.current_editor() == editor, 'invalid-child')
        return True

    def save_notification(self, target):
        # A retained status can change in place. Read it while the notification
        # and its path through the original editor are still live.
        if target is None:
            return False
        role = target.getRoleName()
        if role not in PRESENTED_TEXT and not match_file_presentation('save', role, target.name or '', None, False):
            return False
        path = []
        node = target.get_parent()
        while node != self.document:
            self.need(node is not None and len(path) < 55 and node not in path, 'document')
            path.append(node)
            node = node.get_parent()
        path.reverse()
        depth = len(self.editor_path)
        if len(path) < depth:
            return False
        for offset, (node, slot) in enumerate(zip(path, self.editor_path)):
            position, _, expected_role, original = slot
            if (node.get_index_in_parent() != position or node.getRoleName() != expected_role
                    or offset + 1 != depth and node != original):
                return False
            self.worker_owns(node)
        editor = path[depth - 1] if depth else self.document
        parents = path[depth:]
        if self.file_slot is None:
            in_file = self.flat_file_notification(editor, parents, target)
        else:
            in_file = False
            if parents:
                position, count, section_role, _ = self.file_slot
                section = parents[0]
                expected = self.native_count(editor) - 1 if position == count - 1 else position
                in_file = section.get_index_in_parent() == expected and section.getRoleName() == section_role
                if in_file:
                    name = section.name or ''
                    self.need(name == self.file_owner_name and file_section_owner(section_role, name), 'file-section')
                    parent = editor
                    for child in (*parents, target):
                        position = child.get_index_in_parent()
                        self.need(self.native_child(parent, position, self.native_count(parent)) == child, 'document')
                        parent = child
        if not in_file and parents:
            return False
        state = self.presented_state(target)
        if not in_file:
            if role in PRESENTED_TEXT and self.has_states(state, ('VISIBLE', 'SHOWING')):
                text = target.name or (self.presented_text(target) if self.native_count(target) == 0 else None)
                self.need(text not in ARRIVAL_REFUSALS['save'], 'refused')
            return False
        # The bound section has its own role and name check. Apply the
        # ordinary branch rules only to its descendants.
        wrappers = parents if self.file_slot is None else parents[1:]
        branches = [controls_in_file_branch(node.getRoleName(), node.name or '') for node in wrappers]
        if None in branches or role in BUTTON_ROLES and not all(branches):
            return False
        match = self.presentation(target, role, state, before=False)
        return match is not None and all(
            previous.get(target, (None, None))[1] != match for previous in (self.prior, self.earlier))

    def save_still_pending(self):
        # Inspect only the bound file region's present controls and status.
        # The editor heading and complete structural read are still required.
        editor = self.current_editor()
        file = self.current_file_owner(editor)
        position = self.file_title[0]
        flat = self.file_slot is None
        count = None
        if flat:
            with self.structure_read('file-heading'):
                title, position, count = self.flat_file_heading(file, 'file-heading', pending=True)
                if title is None:
                    self.need(self.current_editor() == editor, 'invalid-child')
                    return False
        with self.structure_read('children'):
            pending = False
            for node, role, _, controls in self.file_children(file, position + 1, {file}, 'children', count=count):
                if role == 'heading':
                    with self.structure_read('file-heading'):
                        self.need(not self.heading_matches(node, 'CV file', 'file-heading'), 'file-heading')
                    break
                if role not in PRESENTED_ROLES or not controls and role in BUTTON_ROLES:
                    continue
                state = self.presented_state(node, 'children')
                if not self.has_states(state, ('VISIBLE', 'SHOWING'), 'children'):
                    continue
                with self.structure_read('children-presentation-read'):
                    if self.presentation(node, role, state, before=False, detail='children'):
                        pending = False
                        break
                    if role in BUTTON_ROLES:
                        pending |= node.name == 'Check this file save'
                    elif role in PRESENTED_TEXT:
                        text = node.name or (self.presented_text(node) if self.native_count(node) == 0 else None)
                        pending |= text == ARRIVAL_PROGRESS['save']
        if flat:
            self.need(self.native_child(file, position, count, flat=True) == title, 'invalid-child')
        current_editor = self.current_editor()
        self.need(current_editor == editor and self.current_file_owner(current_editor) == file, 'invalid-child')
        if pending and self.presentation_timeout == 'no-signal-timeout':
            self.presentation_timeout = 'progress-timeout'
        return pending

    def file_children(self, parent, start, visited, detail, path=(), controls=True, *, count=None):
        flat = self.stage == 'save' and self.file_slot is None and detail != 'binding' and not path
        if count is None:
            count = self.flat_count(parent) if flat else self.native_count(parent, detail)
        elif flat:
            self.check_flat_count(parent, count)
        for position in range(start, count):
            node = self.native_child(parent, position, count, detail, flat=flat)
            self.need(node not in visited and len(visited) < MAX_PRESENTED_NODES and len(path) < 14, 'signal')
            visited.add(node)
            child_detail = 'invalid-child' if flat else detail
            with self.structure_read(child_detail), self.child_read(child_detail, 'role-read'):
                role = node.getRoleName()
                self.need(isinstance(role, str) and role and role not in DOCUMENT_ROLES,
                          self.child_read_detail(child_detail, 'role-invalid'))
            next_path = (*path, (position, count, role, node))
            yield node, role, next_path, controls
            if flat:
                self.check_flat_count(parent, count)
            with self.child_read(detail, 'presentation-read'):
                branch_controls = self.file_branch_controls(node, role, next_path)
            if branch_controls is not None:
                yield from self.file_children(node, 0, visited, detail, next_path, controls and branch_controls)

    def file_branch_controls(self, node, role, path):
        return controls_in_file_branch(role, (node.name or '') if role in WORKSPACE_ROLES else '')

    def inspect_file(self, file, title, *, before=False, confirming=False):
        detail = self.structure_detail(before, 'children', confirming)
        with self.structure_read(detail):
            return self.read_file_presentations(file, title, before, detail)

    def read_file_presentations(self, file, title, before, detail):
        flat = self.stage == 'save' and self.file_slot is None and not before
        count = self.flat_count(file) if flat else self.native_count(file, detail)
        heading_detail = self.structure_detail(before, 'file-heading')
        with self.structure_read(heading_detail):
            title_position = title.get_index_in_parent()
            self.need(self.native_child(file, title_position, count, heading_detail, flat=flat) == title
                      and title.getRoleName() == 'heading'
                      and self.heading_matches(title, 'CV file', heading_detail), heading_detail)
        matches = {}
        baseline = {}
        for node, role, path, controls in self.file_children(file, title_position + 1, {file, title}, detail,
                                                             count=count if flat else None):
            if role == 'heading':
                with self.structure_read(heading_detail):
                    self.need(not self.heading_matches(node, 'CV file', heading_detail), heading_detail)
                break
            state = self.presented_state(node, detail)
            match = None
            if role in PRESENTED_ROLES and (controls or role not in BUTTON_ROLES):
                with self.child_read(detail, 'presentation-read'):
                    match = self.presentation(node, role, state, before=before, detail=detail)
            relative = self.relative_path(path, title_position)
            if before:
                baseline[node] = (relative, match)
            elif match:
                label, version = match
                self.need(label not in matches, 'conflict')
                fresh = node not in self.old and node not in self.earlier
                if node in self.prior and node in self.earlier:
                    # An existing native object can change in place. Both
                    # pre-input reads must place it here without this result.
                    earlier_path, earlier_match = self.earlier[node]
                    prior_path, prior_match = self.prior[node]
                    fresh = relative == earlier_path == prior_path and match not in (earlier_match, prior_match)
                matches[label] = (version, path, fresh)
        if flat:
            self.check_flat_count(file, count)
        if before:
            return baseline
        self.need(len({version for version, _, _ in matches.values()}) <= 1, 'conflict')
        return matches

    def wait(self):
        processed = 0
        save = self.stage == 'save'
        schedule = SaveArrivalSchedule() if self.stage in ('save', 'inspect') else None
        if schedule is not None:
            schedule.delay(time.monotonic(), True)
        try:
            while True:
                self.dispatch(self.presentation_timeout)
                self.need(not self.overflow, 'signal')
                notified = []
                saved_notification = False
                if schedule is not None:
                    self.journey.app.active()
                    self.current_registration()
                while self.queue:
                    processed += 1
                    self.need(processed <= MAX_ARRIVAL_EVENTS, 'signal')
                    kind, source, child = self.queue.popleft()
                    target = self.event_target(source, child, kind)
                    if save:
                        saved_notification |= self.save_notification(target)
                    notified.append(target)
                self.need(not self.overflow, 'signal')
                if schedule is not None:
                    # Notifications can arrive before the full native projection
                    # has settled. The bounded pause supplies no result evidence.
                    delay = schedule.delay(time.monotonic(), any(target is not None for target in notified))
                    if delay > 0:
                        time.sleep(min(.04, delay, max(0, self.deadline - time.monotonic())))
                        continue
                    if save and not saved_notification and self.save_still_pending():
                        time.sleep(min(.04, max(0, self.deadline - time.monotonic())))
                        continue
                    if not save:
                        schedule = None  # Inspect coalesces only before its first full read.
                if self.stage == 'inspect':
                    result = self.read_inspect_when_ready()
                    if result is not None:
                        return result
                    time.sleep(min(.04, max(0, self.deadline - time.monotonic())))
                    continue
                self.current_registration()
                editor, file, title = self.current_file()
                for target in notified:
                    self.reject_reported_failure(editor, target)
                matches = self.inspect_file(file, title)
                if any(fresh for _, _, fresh in matches.values()):
                    self.journey.app.active()
                    self.current_registration()
                    section = self.current_file(confirming=True) if save else self.current_file()
                    self.need(section == (editor, file, title), 'recheck' if save else 'section')
                    self.budget('read-timeout')
                    confirmed = self.inspect_file(file, title, confirming=True) if save else self.inspect_file(file, title)
                    self.need(confirmed == matches, 'presentation')
                    self.budget('read-timeout')
                    return matches
                time.sleep(min(.04, max(0, self.deadline - time.monotonic())))
        except WindowFailure:
            raise
        except Exception:
            raise campaign_failure(arrival_reason(self.stage, 'signal')) from None

    @contextmanager
    def observe(self):
        try:
            self.start()
            yield
        finally:
            self.armed = False
            self.queue.clear()
            retired = True
            for kind in reversed(self.registered):
                try:
                    retired = bool(self.listener.deregister(kind)) and retired
                except Exception:
                    retired = False
            self.need(retired, 'teardown')


class LiveInspectArrival(DraftArrival):
    def __init__(self, journey, tree, chosen, file):
        self.version = file.document.version
        self.receipt, _ = saved_receipt_scope(tree, self.version, arrival_reason('inspect', 'binding'))
        self.receipt_binding = control_binding(tree, self.receipt)
        super().__init__(journey, tree, chosen, 'inspect', receipt_version=self.version)
        self.length = f'Revision 1 · {file.document.size} bytes'
        self.opened = False
        self.readiness_phase = 0
        self.outcome_binding = None
        self.pending_children = None
        self.appended_children = None

    @contextmanager
    def inspect_section(self, detail):
        try:
            yield
        except WindowFailure as error:
            if str(error) != arrival_reason('inspect', 'section'):
                raise
            self.need(False, detail)

    def verify_projection_owner(self):
        self.journey.app.active()
        self.current_registration()

    def confirm_inspect_append(self, file, file_count, receipt, count, prefix, outcome):
        detail = 'readiness'
        self.need(prefix is not None and len(prefix) == 2 and outcome is not None
                  and self.appended_children is None and 2 <= count - len(prefix) <= 5, detail)
        self.verify_projection_owner()
        self.need(self.native_count(file, detail) == file_count
                  and self.native_child(file, self.receipt['position'], file_count, detail) == receipt, detail)
        current = []
        seen = set()
        for position in range(count):
            node = self.native_child(receipt, position, count, detail)
            self.need(node not in seen, detail)
            seen.add(node)
            current.append((node, node.getRoleName(), node.name or ''))

        outcome_node, outcome_position = outcome
        for position, (node, role, name) in enumerate(prefix):
            if position == outcome_position:
                self.need(node == outcome_node, detail)
                name = file_confirmation(self.version)
            self.need(current[position] == (node, role, name), detail)

        suffix = current[len(prefix):]
        compare, role, name = suffix[0]
        self.need(role in BUTTON_ROLES and name == action_label('Compare saved text', self.version)
                  and self.has_states(self.presented_state(compare, detail), AVAILABLE - {'SHOWING'}), detail)
        details, role, name = suffix[-1]
        self.need(role in WORKSPACE_ROLES and name in ('', 'Confirmed file details')
                  and self.native_count(details, detail) > 0, detail)
        heading = self.native_child(details, 0, self.native_count(details, detail), detail)
        self.need(heading.getRoleName() == 'heading'
                  and self.heading_matches(heading, 'Confirmed file details', detail), detail)

        optional = suffix[1:-1]
        if optional and optional[0][1] in BUTTON_ROLES:
            pages, _, name = optional[0]
            self.need(name == action_label('View saved pages', self.version)
                      and self.has_states(self.presented_state(pages, detail), AVAILABLE - {'SHOWING'}), detail)
            optional = optional[1:]
            if optional and optional[0][1] in ('status', 'status bar', 'paragraph'):
                node, _, name = optional[0]
                self.need(not name and not self.presented_text(node, detail=detail), detail)
                optional = optional[1:]
        if optional:
            self.need(len(optional) == 1, detail)
            draft, role, name = optional[0]
            self.need(role in WORKSPACE_ROLES and not name, detail)
            draft_count = self.native_count(draft, detail)
            self.need(2 <= draft_count <= 4, detail)
            children = [self.native_child(draft, position, draft_count, detail) for position in range(draft_count)]
            explanation = ('Continue editing the latest saved draft for this opportunity. Earlier Word version: '
                           f'{FILENAME} · Version {self.version}.')
            self.need(children[0].getRoleName() in PRESENTED_TEXT
                      and self.heading_matches(children[0], explanation, detail)
                      and children[1].getRoleName() in BUTTON_ROLES
                      and children[1].name == action_label('Open current CV draft', self.version), detail)
            tail = children[2:]
            if tail and tail[0].getRoleName() in BUTTON_ROLES:
                self.need(tail[0].name == action_label('Compare with current draft', self.version), detail)
                tail = tail[1:]
            self.need(not tail or (len(tail) == 1 and tail[0].getRoleName() in PRESENTED_TEXT
                                   and not tail[0].name and not self.presented_text(tail[0], detail=detail)), detail)
        self.need(self.native_count(receipt, detail) == count and self.native_count(file, detail) == file_count
                  and self.native_child(file, self.receipt['position'], file_count, detail) == receipt, detail)
        self.verify_projection_owner()
        self.outcome_binding = outcome
        self.readiness_phase = 2
        self.appended_children = tuple(current)

    def inspect_readiness(self, file):
        detail = 'readiness'
        receipt = self.receipt['id']
        file_count = self.native_count(file, detail)
        current = self.native_child(file, self.receipt['position'], file_count, detail)
        self.need(current == receipt and receipt_group(current.getRoleName(), current.name, self.version)
                  and current.getRoleName() == self.receipt['native_role']
                  and current.name == self.receipt['name']
                  and self.has_states(self.presented_state(current, detail), ('VISIBLE',)), detail)
        count = self.native_count(receipt, detail)
        action, outcome, compare = None, None, None
        seen = set()
        children = []
        observed_count = count

        def remember_count(value):
            nonlocal observed_count
            observed_count = value
        back = action_label('Back', self.version)
        comparison = action_label('Compare saved text', self.version)
        pending = f'Checking the saved file… {FILENAME} · Version {self.version}'
        confirmed = file_confirmation(self.version)
        for position in range(count):
            child = self.native_child(receipt, position, count, detail, observe_count=remember_count)
            self.need(child not in seen, detail)
            seen.add(child)
            role, name = child.getRoleName(), child.name or ''
            children.append((child, role, name))
            state = self.presented_state(child, detail)
            if child == self.chosen['id']:
                self.need(position == self.action_path[-1][0] and role == self.action_path[-1][2]
                          and name in (self.chosen['name'], back)
                          and self.has_states(state, AVAILABLE - {'SHOWING'}), detail)
                action = (child, position, name)
            elif role in BUTTON_ROLES and name.startswith(('Back · ', 'Inspect exported CV · ')):
                self.need(False, 'conflict')
            elif role in SAVED_GROUP_ROLES and name.startswith(('Checking the saved file… ', 'File confirmed · ', 'Unconfirmed · ')):
                self.need(not name.startswith('Unconfirmed · '), 'refused')
                self.need(outcome is None and name in (pending, confirmed)
                          and self.has_states(state, ('VISIBLE',)), 'conflict')
                outcome = (child, position, name)
            elif role in BUTTON_ROLES and name.startswith('Compare saved text · '):
                self.need(compare is None and name == comparison
                          and self.has_states(state, AVAILABLE - {'SHOWING'}), 'conflict')
                compare = (child, position)
            if observed_count != count:
                # The child returned at the count change and the whole partial
                # sequence are evidence from this read. A reread cannot erase
                # a substitution or refusal already observed in that prefix.
                prior = self.pending_children
                self.need(prior is not None and len(children) <= len(prior) == count == 2, detail)
                for index, (observed, expected) in enumerate(zip(children, prior)):
                    self.need(observed == expected or (index == 1 and observed == (*expected[:2], confirmed)),
                              detail)
                self.confirm_inspect_append(file, file_count, receipt, observed_count, prior, self.outcome_binding)
                return None
        self.need(action is not None, detail)
        phase = 0 if action[2] == self.chosen['name'] else 1
        self.need(phase or (outcome is None and compare is None), 'conflict')
        if outcome is not None:
            phase = 2 if outcome[2] == pending else 3
            self.need(action[1] < outcome[1] and
                      (self.outcome_binding is None or self.outcome_binding == outcome[:2]), detail)
            if phase == 2:
                # Stock pending exposes only the retained Back and its result
                # group. The result paragraph is inside that group.
                self.need(count == 2 and action[1] == 0 and outcome[1] == 1, detail)
        if compare is not None:
            self.need(phase == 3 and outcome[1] < compare[1], 'conflict')
        self.need(phase >= self.readiness_phase, detail)
        after = self.native_count(receipt, detail)
        self.need(self.native_count(file, detail) == file_count, detail)
        if after != count:
            self.need(phase == 2, detail)
            self.confirm_inspect_append(file, file_count, receipt, after, tuple(children), outcome[:2])
            return None
        if self.appended_children is not None:
            self.need(tuple(children) == self.appended_children and compare is not None, detail)
        self.readiness_phase = phase
        if outcome is not None:
            self.outcome_binding = outcome[:2]
        self.pending_children = tuple(children) if phase == 2 else None
        return None if compare is None else {'back': action[:2], 'outcome': outcome[:2], 'compare': compare}

    def read_inspect_when_ready(self):
        self.verify_projection_owner()
        with self.inspect_section('readiness'):
            original = self.current_file()
            ready = self.inspect_readiness(original[1])
            self.verify_projection_owner()
            self.need(self.current_file() == original, 'readiness')
        if ready is None:
            return None

        def verify(result, detail):
            self.need(result.keys() == ready.keys() and all(
                (path[-1][-1], path[-1][0]) == ready[kind] and fresh
                for kind, (_, path, fresh) in result.items()), detail)

        with self.inspect_section('first-section'):
            self.budget('read-timeout')
            first = self.inspect_file(*original[1:])
            verify(first, 'first-section')
        self.verify_projection_owner()
        with self.inspect_section('second-section'):
            self.need(self.current_file() == original, 'second-section')
            self.budget('read-timeout')
            second = self.inspect_file(*original[1:])
            verify(second, 'second-section')
            self.need(first == second, 'second-section')
        self.verify_projection_owner()
        self.budget('read-timeout')
        return first

    def reject_reported_failure(self, editor, target):
        # Inspect has its own result group inside the exact file panel.
        # Notifications can wake the observer but cannot attest a result.
        pass

    def file_branch_controls(self, node, role, path):
        if node == self.receipt['id'] and len(path) == 1 and receipt_group(role, node.name, self.version):
            return True
        return super().file_branch_controls(node, role, path)

    def inspect_file(self, file, title, *, before=False):
        detail = 'binding' if before else 'section'
        title_position = title.get_index_in_parent()
        remembered, matches, metadata = {}, {}, set()
        receipt_seen = False
        receipt_name = self.receipt['name']
        pending = f'Checking the saved file… {FILENAME} · Version {self.version}'
        current_version = f'Saved file version {self.version}'
        for node, role, path, controls in self.file_children(file, title_position + 1, {file, title}, detail):
            if role == 'heading':
                self.need(not self.heading_matches(node, 'CV file'), detail)
                break
            state = self.presented_state(node)
            if not self.has_states(state, ('VISIBLE',)):
                continue
            name = node.name or ''
            self.need(isinstance(name, str) and len(name) <= 4096, 'signal')
            if node == self.receipt['id'] or name == receipt_name:
                self.need(not receipt_seen and len(path) == 1 and node == self.receipt['id']
                          and receipt_group(role, name, self.version) and role == self.receipt['native_role']
                          and path[0][0] == self.receipt['position'], detail)
                receipt_seen = True
            value = name or (self.presented_text(node) if role in PRESENTED_TEXT and self.native_count(node) == 0 else '')
            if role in SAVED_GROUP_ROLES and (saved := SAVED_GROUP_PRESENTATION.fullmatch(name)):
                self.need(saved[1] == self.version and name.endswith(self.length), detail)
                metadata.update(('version', 'length'))
            if role in PRESENTED_TEXT and value:
                for kind, prefix, expected in (('version', 'Saved file version ', current_version),
                                               ('length', 'Revision 1 · ', self.length)):
                    if value.startswith(prefix):
                        self.need(value == expected, detail)
                        metadata.add(kind)
            if node == self.chosen['id']:
                back = action_label('Back', self.version)
                self.opened |= not before and name == back
                expected = back if self.opened else self.chosen['name']
                relative = self.relative_path(path, title_position)
                original = self.relative_path(self.action_path, self.file_title[0])
                self.need(controls and receipt_seen and node.get_parent() == self.receipt['id']
                          and name == expected and relative == original
                          and self.has_states(state, AVAILABLE - {'SHOWING'}), detail)
                remembered[node] = (relative, None)
                matches['back'] = (node, path, state)
            elif role in BUTTON_ROLES and name.startswith((f'Back · {FILENAME}', f'Inspect exported CV · {FILENAME}')):
                self.need(not controls, 'conflict')
            kind = None
            if role in SAVED_GROUP_ROLES and name.startswith(('File confirmed · ', 'Unconfirmed · ',
                                                              'Checking the saved file… ')):
                self.need(not before and controls, 'conflict')
                self.need(not name.startswith('Unconfirmed · '), 'refused')
                self.need(name in (file_confirmation(self.version), pending), 'conflict')
                kind = 'outcome'
                self.presentation_timeout = 'progress-timeout' if name == pending else 'presentation-timeout'
            elif role in BUTTON_ROLES and name.startswith('Compare saved text · '):
                self.need(not before and controls and name == action_label('Compare saved text', self.version)
                          and self.has_states(state, AVAILABLE - {'SHOWING'}), 'conflict')
                kind = 'compare'
            if kind is not None:
                self.need(kind not in matches and receipt_seen and node.get_parent() == self.receipt['id'], 'conflict')
                matches[kind] = (node, path, state)
        self.need(receipt_seen and metadata == {'version', 'length'} and self.chosen['id'] in remembered, detail)
        if before:
            return remembered
        back, _, back_state = matches['back']
        outcome = matches.get('outcome')
        self.need(self.opened or len(matches) == 1, 'conflict')
        if outcome is not None:
            self.need(outcome[0].get_parent() == back.get_parent(), 'conflict')
        focused = self.has_states(back_state, ('FOCUSED',))
        transferred = outcome is not None and self.has_states(outcome[2], ('FOCUSED', 'FOCUSABLE'))
        self.need(focused != transferred, 'presentation')
        if 'compare' not in matches:
            return {}
        compare, _, _ = matches['compare']
        self.need(outcome is not None and outcome[0].name == file_confirmation(self.version)
                  and compare.get_parent() == back.get_parent(), 'conflict')
        return {kind: (self.version, path, True) for kind, (_, path, _) in matches.items()}


class Journey:
    def __init__(self, app, mark):
        self.app, self.mark = app, mark
        self.ancestry = getattr(app, 'campaign_ancestry', None)
        self.starting_document_path = getattr(app, 'campaign_document_ancestry', None)
        self.after_draft = False
        self.word_choice_inverse_labels = False
        self.first_copy_tree_stage = None
        self.word_confirmation_stage = None
        self.input_tree_step = None

    def snapshot(self):
        def reason(stage):
            if self.input_tree_step:
                return InputTreeFailure(self.input_tree_step, stage)
            if self.word_confirmation_stage:
                return WordConfirmationFailure(self.word_confirmation_stage + '-' + stage)
            if self.first_copy_tree_stage:
                return FirstCopyTreeFailure(self.first_copy_tree_stage, stage)
            return WindowFailure('campaign-draft-tree-' + stage if self.after_draft else 'campaign-tree')

        try:
            options = {}
            if self.input_tree_step or self.first_copy_tree_stage:
                options['interactive_diagnostics'] = 'word-copy'
            elif self.after_draft:
                options['interactive_diagnostics'] = self.after_draft
            if self.word_choice_inverse_labels:
                options['inverse_labels'] = True
            rows, view = self.app.snapshot(today=True, interactive=True, **options)
        except WindowFailure as error:
            if error.reason == 'window-identity' or (self.after_draft and error.reason in POST_DRAFT_TREE_REASONS):
                raise
            stage = 'acquisition'
            if self.input_tree_step and error.reason in POST_DRAFT_TREE_REASONS:
                guard = error.reason.removeprefix('campaign-draft-tree-')
                if guard in INPUT_TREE_GUARDS:
                    stage = guard
            if self.first_copy_tree_stage and error.reason in POST_DRAFT_TREE_REASONS:
                guard = error.reason.removeprefix('campaign-draft-tree-')
                if guard.startswith('recheck-') or guard in ('root-change', 'embedding-recheck'):
                    stage = 'recheck'
                elif self.word_confirmation_stage and guard in CONFIRMATION_TREE_GUARDS:
                    stage = guard
            raise reason(stage) from None
        try:
            projected = campaign_window_rows(rows, self.app.process.pid)
        except WindowFailure as error:
            if error.reason != 'campaign-tree' or not (self.after_draft or self.first_copy_tree_stage or self.input_tree_step):
                raise
            stage = (first_copy_projection_guard(rows, self.app.process.pid, self.ancestry)
                     if self.first_copy_tree_stage else 'projection')
            raise reason(stage) from None
        current = campaign_ancestry(projected)
        if self.ancestry is not None and current != self.ancestry:
            raise reason('ancestry')
        if self.starting_document_path is not None:
            try:
                path = campaign_document_path(projected)
            except WindowFailure as error:
                if error.reason != 'campaign-tree' or not (self.after_draft or self.first_copy_tree_stage or self.input_tree_step):
                    raise
                raise reason('document') from None
            if path != self.starting_document_path:
                raise reason('document')
        if self.word_choice_inverse_labels:
            # The actionable frame projection cannot hide a competing
            # label or description claim from another application branch.
            relation_fields = ('label_for_ids', 'description_for_ids', 'description_ids')
            projected_ids = {row['id'] for row in projected}
            if not all(isinstance(row.get(field), tuple) for row in rows for field in relation_fields):
                raise reason('projection')
            if any(projected_ids.intersection(row[field])
                   for row in rows if row['id'] not in projected_ids for field in relation_fields):
                raise reason('projection')
        self.ancestry = current
        return projected, view

    def retain_document(self):
        tree, _ = self.snapshot()
        path = campaign_document_path(tree)
        require(path is not None, 'campaign-tree')
        self.starting_document_path = path

    def wait(self, test, reason, limit=15, *, preserve=()):
        deadline = time.monotonic() + limit
        refusal = reason
        while time.monotonic() < deadline:
            try:
                tree, view = self.snapshot()
                result = test(tree, view)
                if result:
                    return result
            except WindowFailure as error:
                if isinstance(error, InputTreeFailure):
                    raise
                if error.reason in POST_DRAFT_TREE_REASONS or error.reason in (
                        'window-identity', 'campaign-window', 'campaign-readiness', 'campaign-tree',
                        'campaign-keyboard', 'campaign-focus'):
                    raise
                if error.reason in preserve:
                    refusal = error.reason
            time.sleep(.12)
        raise campaign_failure(refusal)

    def arrival_snapshot(self, deadline, stage, *, positioning=False):
        reason = arrival_reason(stage, 'position-timeout' if positioning else 'read-timeout')
        require(time.monotonic() < deadline, reason)
        result = self.snapshot()
        require(time.monotonic() < deadline, reason)
        return result

    def owned_keyboard(self):
        self.app.active()
        focused = command('xdotool', 'getwindowfocus', reason='campaign-keyboard').strip()
        require(focused.isdecimal() and int(focused) == int(self.app.window, 16), 'campaign-keyboard')

    def key(self, key, *, before_dispatch=None):
        require(key in ('Tab', 'shift+Tab', 'Return', 'space', 'End', 'ctrl+a'), 'campaign-input')
        self.owned_keyboard()
        if before_dispatch is not None:
            before_dispatch()
        command('xdotool', 'key', '--clearmodifiers', key, reason='campaign-input')

    def focus(self, selector, reason, reverse=False, *, verified=False, input_budget=None):
        deadline = time.monotonic() + 40
        if not verified:
            self.wait(lambda tree, view: bool(selector(tree)), reason)
        for _ in range(90):
            require(time.monotonic() < deadline, reason)
            if input_budget is not None:
                input_budget()
            tree, view = self.snapshot()
            if input_budget is not None:
                input_budget()
            node = focus_leaf(tree)
            choices = selector(tree)
            if choices and node is not None and node['id'] == unique(choices, reason)['id']:
                if in_view(node, view) and AVAILABLE <= node['states']:
                    return node
                time.sleep(.08)
                continue
            navigation = 'shift+Tab' if reverse else 'Tab'
            if input_budget is None:
                self.key(navigation)
            else:
                input_budget()
                self.key(navigation, before_dispatch=input_budget)
            time.sleep(.06)
        raise campaign_failure(reason)

    def activate_initial_goal(self, initial, reason, reverse):
        def read():
            tree, view = self.snapshot()
            try:
                control, bindings = verify_initial_empty_today(tree, view, self.app.process.pid,
                                                               self.starting_document_path)
                require(bindings == initial, 'campaign-tree')
            except WindowFailure as error:
                if self.input_tree_step and error.reason == 'campaign-tree':
                    raise InputTreeFailure(self.input_tree_step, 'binding') from None
                raise
            focus = focus_leaf(tree)
            return focus is not None and focus['id'] == control['id']

        read()
        deadline = time.monotonic() + 40
        for _ in range(90):
            require(time.monotonic() < deadline, reason)
            if read():
                require(read(), reason)
                require(time.monotonic() < deadline, reason)
                self.key('Return')
                self.starting_document_path = None
                self.app.campaign_document_ancestry = None
                self.app.campaign_initial_today = None
                return
            require(time.monotonic() < deadline, reason)
            self.key('shift+Tab' if reverse else 'Tab')
            time.sleep(.06)
        raise campaign_failure(reason)

    def activate(self, name, reason='campaign-control', *, selector=None, reverse=False, witness=None, verified=False,
                 retain=False, focus_reason=None, preserve=(), arrival=None, guarded_return=None,
                 input_budget=None):
        initial = getattr(self.app, 'campaign_initial_today', None)
        if name == 'Create a goal' and initial is not None:
            require(selector is None and witness is None and not retain and arrival is None
                    and guarded_return is None and input_budget is None, 'campaign-input')
            self.activate_initial_goal(initial, reason, reverse)
            return
        selector = selector or (lambda tree: named_buttons(tree, name))
        if retain:
            find = selector

            expected_binding = self.wait(lambda tree, view: control_binding(tree, unique(find(tree), reason)),
                                         reason, preserve=preserve)
            reason = focus_reason or reason

            def selector(tree):
                with draft_refusal(reason, preserve=preserve):
                    control = unique(find(tree), reason)
                    require(control_binding(tree, control) == expected_binding, reason)
                    return [control]

            verified = True
        with draft_refusal(reason, preserve=preserve) if retain else nullcontext():
            if input_budget is None:
                expected = self.focus(selector, reason, reverse, verified=True) if verified else self.focus(selector, reason, reverse)
            else:
                require(verified, 'campaign-input')
                expected = self.focus(selector, reason, reverse, verified=True, input_budget=input_budget)
                input_budget()
            tree, view = self.snapshot()
            if input_budget is not None:
                input_budget()
            chosen = unique(selector(tree), reason)
            focused = focus_leaf(tree)
            require(focused is not None and chosen['id'] == expected['id'] == focused['id'] and in_view(chosen, view)
                    and AVAILABLE <= chosen['states'], reason)
            if witness is not None:
                require(witness(tree, chosen, view), reason)
            if input_budget is not None:
                input_budget()
            if guarded_return is not None:
                require(verified and not retain and arrival is None, 'campaign-input')
                return guarded_return(tree, view, chosen)
            if arrival is None:
                if input_budget is None:
                    self.key('Return')
                else:
                    self.key('Return', before_dispatch=input_budget)
            else:
                require(input_budget is None and (arrival, name) in (('review', 'Review CV file'),
                                                                     ('save', REVIEWED_SAVE)), 'campaign-input')
                observed = DraftArrival(self, tree, chosen, arrival)
                with observed.observe():
                    self.key('Return')
                    self.after_draft = arrival
                    observed.wait()
                observed.budget('teardown')
                return observed.deadline
        if name == 'Create a goal' and self.starting_document_path is not None:
            self.starting_document_path = None
            self.app.campaign_document_ancestry = None

    def text(self, label, value, roles=ENTRIES, *, heading=None):
        def selector(tree):
            choices = named_input(tree, label, roles)
            if heading is not None and choices:
                form_context(tree, choices[0], heading)
            return choices

        chosen = self.focus(selector, 'campaign-input')
        require('EDITABLE' in chosen['states'], 'campaign-input')
        self.key('ctrl+a')
        tree, view = self.snapshot()
        row = unique(selector(tree), 'campaign-input')
        focused = focus_leaf(tree)
        require(focused is not None and row['id'] == chosen['id'] == focused['id'] and 'EDITABLE' in row['states']
                and in_view(row, view), 'campaign-input')
        self.owned_keyboard()
        command('xdotool', 'type', '--clearmodifiers', '--delay', '8', value, reason='campaign-input')
        self.wait(lambda tree, view: any(row['id'] == chosen['id'] and row['text'] == value and
                  'FOCUSED' in row['states'] and in_view(row, view) for row in selector(tree)), 'campaign-input')

    def form_control(self, selector, heading):
        reason = 'campaign-input'
        focused = self.focus(selector, reason)
        tree, view = self.snapshot()
        current = unique(selector(tree), reason)
        leaf = focus_leaf(tree)
        require(leaf is not None and focused['id'] == current['id'] == leaf['id'] and
                AVAILABLE <= current['states'] and in_view(current, view), reason)
        return tree, current, form_context(tree, current, heading)

    def refreshed_form_control(self, tree, view, selector, heading, context):
        reason = 'campaign-input'
        current = unique(selector(tree), reason)
        require(form_context(tree, current, heading) == context, reason)
        leaf = focus_leaf(tree)
        if leaf is None or leaf['id'] != current['id'] or not in_view(current, view):
            return None
        require(AVAILABLE <= current['states'], reason)
        return current

    def select_last(self, label, expected, *, heading):
        selector = lambda tree: named_input(tree, label, SELECTS)
        tree, row, context = self.form_control(selector, heading)
        before = selected_values(tree, row)
        require(expected not in before and row['text'] != expected, 'campaign-input')
        self.key('End')

        def selected(tree, view):
            current = self.refreshed_form_control(tree, view, selector, heading, context)
            return current is not None and observed_option(tree, current, expected)

        self.wait(selected, 'campaign-input')

    def material_entry(self, inputs):
        # The loading screen has both headings. Only its explicit waiting
        # state can defer the first input in this same selected document.
        deadline = time.monotonic() + 15
        reason = 'campaign-draft-material-arrival'
        while time.monotonic() < deadline:
            tree, view = self.snapshot()
            ready = material_form(tree, inputs, allow_loading=True)
            require(time.monotonic() < deadline, reason)
            if ready:
                return tree, view
            time.sleep(.12)
        raise campaign_failure(reason)

    def check_fact(self, name):
        selector = lambda tree: named_input(tree, name, CHECKBOXES)
        _, row, context = self.form_control(selector, MATERIAL_FORM)
        require('CHECKED' not in row['states'], 'campaign-input')
        self.key('space')

        def checked(tree, view):
            current = self.refreshed_form_control(tree, view, selector, MATERIAL_FORM, context)
            return current is not None and 'CHECKED' in current['states']

        self.wait(checked, 'campaign-input')

    def scan_inspect_receipt(self, groups, reason, first, deadline):
        timeout = arrival_reason('inspect', 'position-timeout')
        tree, view = first
        first_focus = focus_leaf(tree)
        require(first_focus is not None, reason)
        focus_id = first_focus['id']
        initial_view = view
        expected = None
        seen = set()
        previous = None

        def distance(group):
            rects = [row['rect'] for row in group]
            require(all(rect and min(rect[2:]) > 0 for rect in rects), reason)
            left, top, width, height = view
            require(all(left <= rect[0] and rect[0] + rect[2] <= left + width for rect in rects), reason)
            start = min(rect[1] for rect in rects)
            end = max(rect[1] + rect[3] for rect in rects)
            require(end - start <= height, reason)
            return max(top - start, 0), max(end - top - height, 0)

        for _ in range(25):
            require(time.monotonic() < deadline, timeout)
            actual = groups(tree)
            require(time.monotonic() < deadline, timeout)
            focused = focus_leaf(tree)
            require(view == initial_view and focused is not None and focused['id'] == focus_id, reason)
            identity = tuple(tuple((row['id'], row['role'], row['parent'], row['actual_parent'],
                                    row['position'], values(row)) for row in group) for group in actual)
            if expected is None:
                expected = identity
            require(identity == expected, reason)
            seen.update(i for i, group in enumerate(actual) if all(in_view(row, view) for row in group))
            if len(seen) == len(actual):
                return
            if previous is not None:
                moved, old_distance = previous
                require(moved in seen or sum(distance(actual[moved])) < old_distance, reason)

            target = next(i for i in range(len(actual)) if i not in seen)
            above, below = distance(actual[target])
            require(above or below, reason)
            previous = target, above + below
            left, top, _, height = view
            self.owned_keyboard()
            with draft_refusal(reason):
                require(time.monotonic() < deadline, timeout)
                command('xdotool', 'mousemove', str(left + 8), str(top + height // 2),
                        'click', '--repeat', '1', '4' if above else '5', reason='campaign-input')
            time.sleep(.15)
            tree, view = self.arrival_snapshot(deadline, 'inspect', positioning=True)
        raise campaign_failure(reason)

    def scan(self, groups, reason, *, settle_last=False, preserve=(), first=None, arrival=None, input_budget=None):
        if self.after_draft == 'inspect' and reason == inspect_reason('position') and first is not None and arrival is not None:
            return self.scan_inspect_receipt(groups, reason, first, arrival)
        if input_budget is not None:
            input_budget()
        initial = (self.wait(lambda tree, view: groups(tree), reason, preserve=preserve)
                   if first is None else groups(first[0]))
        expected = tuple(tuple((row['id'], row['role'], values(row)) for row in group) for group in initial)
        seen = set()
        deadline = arrival if arrival is not None else time.monotonic() + 35 if input_budget is None else None
        deadline_reason = arrival_reason(self.after_draft, 'position-timeout') if arrival is not None else reason
        for index in range(25):
            if input_budget is not None:
                input_budget()
            else:
                require(time.monotonic() < deadline, deadline_reason)
            if first is not None and index == 0:
                tree, view = first
            elif arrival is not None:
                tree, view = self.arrival_snapshot(deadline, self.after_draft, positioning=True)
            else:
                tree, view = self.snapshot()
            if input_budget is not None:
                input_budget()
            actual = groups(tree)
            if input_budget is not None:
                input_budget()
            if arrival is not None:
                require(time.monotonic() < deadline, deadline_reason)
            require(tuple(tuple((row['id'], row['role'], values(row)) for row in group) for group in actual) == expected, reason)
            seen.update(i for i, group in enumerate(actual) if all(in_view(row, view) for row in group))
            complete = len(seen) == len(initial)
            if complete and (not settle_last or all(in_view(row, view) for row in actual[-1])):
                if input_budget is not None:
                    input_budget()
                return
            last = actual[-1][-1] if settle_last else None
            above = complete and last is not None and last['rect'] and last['rect'][1] < view[1]
            direction, count = ('4', '36') if index == 0 else ('4' if above else '5', '2')
            left, top, _, height = view
            self.owned_keyboard()
            staged_reason = reason in DRAFT_ENTRY_REASONS | ORIGINAL_SAVE_REASONS | LIVE_INSPECT_REASONS
            with draft_refusal(reason) if staged_reason else nullcontext():
                if input_budget is not None:
                    input_budget()
                command('xdotool', 'mousemove', str(left + 8), str(top + height // 2), 'click', '--repeat', count,
                        direction, reason='campaign-input' if staged_reason else reason)
            if input_budget is not None:
                time.sleep(min(.15, input_budget()))
            else:
                time.sleep(.15)
        raise campaign_failure(reason)

    def read(self, *expected, reason='campaign-control', roles=VALUES):
        self.scan(lambda tree: [[leaf_projection(tree, item, reason, roles)] for item in expected], reason)


def open_goal(journey):
    journey.activate(f'Open goal, {GOAL}, Most recent goal')
    journey.read(GOAL, roles={'heading'})


def create_inputs(journey, *, word_copy=False):
    def step(name):
        if word_copy:
            journey.input_tree_step = name

    try:
        enter_goal_and_facts(journey, step, word_copy=word_copy)
    finally:
        if word_copy:
            journey.input_tree_step = None


def enter_goal_and_facts(journey, step, *, word_copy=False):
    step('create')
    journey.activate('Create a goal')
    step('goal-title')
    journey.text('Goal title', GOAL)
    step('goal-save')
    journey.activate('Save goal')
    journey.read(GOAL, roles={'heading'})
    journey.read('Goal saved on this device')
    step('profile')
    journey.activate('Back to Today')
    journey.activate('Career profile')
    # Confirm the last intended passage first. The ordinary profile presents
    # the latest confirmation first, which is the material request's order.
    for index, (words, source) in enumerate(reversed(FACTS)):
        fact = 'fact-two' if index == 0 else 'fact-one'
        step(fact + '-entry')
        journey.activate('Add a fact')
        journey.select_last('Type', 'Employment', heading='Add a fact')
        journey.text('What did you do?', words)
        journey.text('Source reference', source)
        step(fact + '-review')
        journey.activate('Review fact')
        journey.read('Review fact', 'Employment', roles={'heading'})
        read_profile_source(journey, words, source, 'Source reference:')
        step(fact + '-save')
        journey.activate('Confirm and save')
        if word_copy:
            step(fact + '-readback')
            read_saved_profile_fact(journey, words, source, 'Source:')
        else:
            read_profile_source(journey, words, source, 'Source:')
    step('today')
    journey.activate('Back to Today')
    journey.read('Today', roles={'heading'})
    journey.mark('goal-and-facts-confirmed')


def read_profile_source(journey, words, source, caption):
    reason = 'campaign-input'
    def groups(tree):
        content = leaf_projection(tree, words, reason)
        index = index_nodes(tree)
        for ancestor in ancestors(index, content):
            owner = index[ancestor]
            rows = children(tree, owner)
            if any(row['role'] in VALUES and values(row) in ({source}, {f'{caption} {source}'}) for row in rows):
                complete = [row for row in rows if row['role'] in VALUES and values(row) == {f'{caption} {source}'}]
                if complete:
                    source_rows = [leaf_projection(tree, f'{caption} {source}', reason, within=rows)]
                else:
                    source_rows = [leaf_projection(tree, caption, reason, within=rows), leaf_projection(tree, source, reason, within=rows)]
                require(tree.index(content) < tree.index(source_rows[0]), reason)
                return [[content], source_rows]
        raise WindowFailure(reason)
    journey.scan(groups, reason)


def saved_profile_notices(tree):
    return {phrase for row in tree if visible_readonly(row)
            for value in values(row) for phrase in FACT_READBACK_REFUSALS if phrase in value}


def saved_profile_scope(tree, reason):
    index = index_nodes(tree)
    profile = leaf_projection(tree, 'Career profile', reason, {'heading'})
    owner = unique([index[key] for key in ancestors(index, profile)
                    if index[key]['role'] in REGION_ROLES and index[key]['name'] == 'Career profile'
                    and visible_readonly(index[key])], reason)
    return index, profile, owner


def saved_fact_groups(tree, words, source, *, refreshing=False):
    reason = 'campaign-input'
    notices = saved_profile_notices(tree)
    require(FACT_REFRESH_FAILED not in notices and (refreshing or not notices), reason)
    if not refreshing:
        require(not any(FACT_REFRESHING in values(row) for row in tree if visible_readonly(row)), reason)
    index, profile, owner = saved_profile_scope(tree, reason)
    if refreshing:
        scoped = children(tree, owner)
        leaf_projection(tree, FACT_REFRESHING, reason, within=scoped)
        leaf_projection(tree, FACT_SESSION_ONLY, reason, within=scoped)
    content = leaf_projection(tree, words, reason, within=children(tree, owner))
    record = unique([index[key] for key in ancestors(index, content)
                     if index[key]['role'] == index[key]['native_role'] == 'article'
                     and owner['id'] in ancestors(index, index[key]) and visible_readonly(index[key])], reason)
    local = children(tree, record)
    category = leaf_projection(tree, 'Employment', reason, {'heading'}, within=local)
    confirmed = leaf_projection(tree, 'Confirmed by you · Saved on this device', reason, within=local)
    cue = 'Source:'
    complete = cue + ' ' + source
    carriers = [row for row in local if row['role'] in VALUES and visible_readonly(row)
                and any(value.startswith(('Source:', 'Source reference:')) for value in values(row))]
    require(carriers and all(values(row) in ({cue}, {complete}) for row in carriers), reason)
    if any(values(row) == {complete} for row in carriers):
        whole = leaf_projection(tree, complete, reason, within=local)
        branch = next((index[key] for key in [whole['id'], *ancestors(index, whole)]
                       if index[key]['role'] == 'paragraph' and record['id'] in ancestors(index, index[key])), whole)
        require(all(row is branch or branch['id'] in ancestors(index, row) for row in carriers), reason)
        reference = [whole]
    else:
        label = leaf_projection(tree, cue, reason, within=local)
        citation = leaf_projection(tree, source, reason, within=local)
        branch = next((index[key] for key in ancestors(index, label)
                       if index[key]['role'] == 'paragraph' and record['id'] in ancestors(index, index[key])), None)
        require(branch is not None and branch['id'] in ancestors(index, citation), reason)
        reference = [label, citation]
    require(all(not values(row) or values(row) in ({cue}, {source}, {complete})
                for row in children(tree, branch) if row['role'] in VALUES and visible_readonly(row)), reason)
    ordered = [category, content, *reference, confirmed]
    require(all(tree.index(left) < tree.index(right) for left, right in zip(ordered, ordered[1:])), reason)
    return [[profile], [category], [content, *reference], [confirmed]], record


def read_saved_profile_fact(journey, words, source, caption):
    require(journey.input_tree_step in FACT_READBACK_STEPS and caption == 'Source:', 'campaign-input')
    deadline = time.monotonic() + 15

    def budget():
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise InputTreeFailure(journey.input_tree_step, 'deadline')
        return remaining

    def saved_projection(tree):
        try:
            groups, record = saved_fact_groups(tree, words, source)
            return groups, (record['id'], record['parent'], record['role'], values(record))
        except WindowFailure as error:
            if error.reason == 'campaign-input':
                raise InputTreeFailure(journey.input_tree_step, 'binding') from None
            if error.reason == 'campaign-tree':
                raise InputTreeFailure(journey.input_tree_step, 'projection') from None
            raise

    journey.owned_keyboard()
    time.sleep(min(FACT_REDRAW_PAUSE, budget()))
    budget()
    journey.owned_keyboard()
    budget()
    while True:
        first = journey.snapshot()
        budget()
        tree, _ = first
        notices = saved_profile_notices(tree)
        if FACT_REFRESH_FAILED in notices:
            raise InputTreeFailure(journey.input_tree_step, 'binding')
        headings = [row for row in tree if row['role'] == 'heading' and visible_readonly(row)]
        profile = any(values(row) == {'Career profile'} for row in headings)
        review = any(values(row) == {'Review fact'} for row in headings)
        texts = [values(row) for row in tree if row['role'] in VALUES and visible_readonly(row)]
        actions = [row for row in tree if row['role'] in BUTTON_ROLES and row['name'] == 'Saving…'
                   and visible_readonly(row)]
        original_review = ({words} in texts and ({f'Source reference: {source}'} in texts
                                                  or {'Source reference:'} in texts and {source} in texts))
        loading = profile and not review and {FACT_REFRESHING} in texts
        if FACT_SESSION_ONLY in notices:
            if not loading:
                raise InputTreeFailure(journey.input_tree_step, 'binding')
            try:
                # The verified row shown during refresh only qualifies this wait.
                saved_fact_groups(tree, words, source, refreshing=True)
            except WindowFailure as error:
                if error.reason == 'campaign-input':
                    raise InputTreeFailure(journey.input_tree_step, 'binding') from None
                if error.reason == 'campaign-tree':
                    raise InputTreeFailure(journey.input_tree_step, 'projection') from None
                raise
        waiting = loading or review and not profile and original_review and len(actions) == 1
        if not waiting:
            break
        time.sleep(min(.12, budget()))
        budget()

    initial, binding = saved_projection(first[0])

    def bindings(groups):
        return tuple(tuple((row['id'], row['parent'], row['role'], values(row)) for row in group) for group in groups)

    expected = bindings(initial)

    def groups(tree):
        rows, current = saved_projection(tree)
        if current != binding or bindings(rows) != expected:
            raise InputTreeFailure(journey.input_tree_step, 'binding')
        return rows

    journey.scan(groups, 'campaign-input', first=first, input_budget=budget)


def publication_reason(shortlist, detail):
    return 'campaign-' + ('shortlist-' if shortlist else 'picker-') + detail


def caption_words(text):
    # Native line layout can add ordinary whitespace around complete words.
    # In particular, do not join tokens or normalize a character inside a URL.
    return re.sub(r'[ \t\r\n]+', ' ', text).strip(' ')


def caption_values(row):
    return {word for value in (row['name'], row['text']) if (word := caption_words(value))}


def immediate_children(tree, owner):
    return [row for row in tree if row['parent'] == owner['id']]


def branch_under(index, root, row):
    lineage = [row['id'], *ancestors(index, row)]
    if root['id'] not in lineage[1:]:
        return None
    return index[lineage[lineage.index(root['id']) - 1]]


def visible_readonly(row):
    return 'VISIBLE' in row['states'] and not row['states'] & {'EDITABLE', 'DEFUNCT'}


def structural_layout(row, *, name=''):
    return (row['role'] == row['native_role'] and row['role'] in LAYOUT_ROLES and row['name'] in ('', name)
            and not row['states'] & {'FOCUSED', 'FOCUSABLE', 'ACTIVE', 'EDITABLE'})


def heading_projection(tree, heading, expected, reason):
    chain = [heading]
    current = heading
    while True:
        require(visible_readonly(current), reason)
        allowed = {expected, ''} if current is not heading else {expected, '', '\ufffc'}
        require(current['name'] in {expected, ''} and current['text'] in allowed, reason)
        descendants = immediate_children(tree, current)
        if not descendants:
            require(values(current) == {expected}, reason)
            return chain
        require(len(descendants) == 1, reason)
        child = descendants[0]
        require(child['role'] in CAPTION_ROLES | {'label'} and child['position'] == 0, reason)
        chain.append(child)
        current = child


def owned_heading(tree, index, root, branch, expected, reason, *, branch_reason=None):
    # The leading heading branch is independent of the action and its
    # description. Requirements and later headings belong to other branches.
    branch_reason = branch_reason or reason
    candidates = [row for row in tree if row['role'] == row['native_role'] == 'heading'
                  and branch_under(index, root, row) == branch and visible_readonly(row)]
    require(len(candidates) == 1, branch_reason)
    heading = candidates[0]
    for key in ancestors(index, heading):
        if key == root['id']:
            break
        require(structural_layout(index[key]), branch_reason)
    return heading_projection(tree, heading, expected, reason)


def shortlist_publication_context(tree, index, owner, choice, proof):
    row_reason = publication_reason(True, 'row-owner')
    list_reason = publication_reason(True, 'ranked-list')
    region_reason = publication_reason(True, 'region')
    workspace_reason = publication_reason(True, 'goal-workspace')
    goal_branch_reason = publication_reason(True, 'goal-heading-branch')
    goal_reason = publication_reason(True, 'selected-goal')
    title_reason = publication_reason(True, 'row-title')
    content_reason = publication_reason(True, 'content-ancestry')

    ranked = index.get(owner['parent'])
    require(ranked is not None and ranked['role'] == ranked['native_role'] == 'list'
            and ranked['name'] == RANKED_LIST_NAME, list_reason)
    choices_branch = branch_under(index, owner, choice)
    caption_branch = branch_under(index, owner, proof.caption)
    require(choices_branch is not None and caption_branch is not None and choices_branch != caption_branch
            and tree.index(caption_branch) < tree.index(choices_branch), row_reason)
    parts = immediate_children(tree, owner)
    require(parts and parts[0] not in (choices_branch, caption_branch), title_reason)
    title = owned_heading(tree, index, owner, parts[0], ROLE, title_reason)

    # The normal renderer can expose the content div or flatten it into the
    # named section. No named sibling container can be used as that div.
    region = index.get(ranked['parent'])
    if region is not None and structural_layout(region):
        region = index.get(region['parent'])
    require(region is not None and region['role'] == region['native_role']
            and region['role'] in REGION_ROLES and region['name'] == SHORTLIST_NAME, region_reason)
    region_children = immediate_children(tree, region)
    ranked_branch = branch_under(index, region, ranked)
    require(region_children and ranked_branch is not None and region_children[0] != ranked_branch, region_reason)
    heading = owned_heading(tree, index, region, region_children[0], SHORTLIST_NAME, region_reason)

    documents = [candidate for candidate in tree if candidate['role'] in DOCUMENT_ROLES]
    require(len(documents) == 1, publication_reason(True, 'document-count'))
    document = documents[0]
    require(document['role'] == document['native_role'], publication_reason(True, 'document-native-role'))
    require({'VISIBLE', 'SHOWING'} <= document['states'], publication_reason(True, 'document-visibility'))

    workspace = index.get(region['parent'])
    require(workspace is not None, workspace_reason)
    if workspace['role'] == 'landmark' and workspace['parent'] == document['id']:
        # WebKit can flatten the unnamed goal section into its native main landmark.
        require(structural_layout(workspace) and workspace['actual_parent'] == document['id']
                and region['role'] == 'landmark' and region['actual_parent'] == workspace['id']
                and document.get('pid') and region.get('pid') == workspace.get('pid') == document.get('pid'),
                workspace_reason)
    else:
        # The existing layouts can expose one anonymous direct holder of the shortlist.
        if structural_layout(workspace) and immediate_children(tree, workspace) == [region]:
            workspace = index.get(workspace['parent'])
        require(workspace is not None and workspace['role'] in WORKSPACE_ROLES
                and structural_layout(workspace, name=GOAL), workspace_reason)

    sections = immediate_children(tree, workspace)
    shortlist_branch = branch_under(index, workspace, region)
    require(sections and shortlist_branch is not None and sections[0] != shortlist_branch, goal_branch_reason)
    goal = owned_heading(tree, index, workspace, sections[0], GOAL, goal_reason,
                         branch_reason=goal_branch_reason)

    evidence = [owner, choice, proof.caption, proof.related, proof.leaf, ranked, region, workspace,
                *title, *heading, *goal]
    for node in evidence:
        lineage = [node['id'], *ancestors(index, node)]
        require(document['id'] in lineage[1:], publication_reason(True, 'document-lineage'))
        content = [index[key] for key in lineage[:lineage.index(document['id'])]]
        require(all(visible_readonly(row) and row['actual_parent'] == row['parent']
                    and row.get('pid') == document.get('pid') for row in content), content_reason)
    return evidence, workspace['id']


def publication_context(tree, owner, choice, proof, *, shortlist=False):
    reason = publication_reason(shortlist, 'enclosing-view')
    index = index_nodes(tree)
    if shortlist:
        return shortlist_publication_context(tree, index, owner, choice, proof)
    heading = leaf_projection(tree, 'Campaign document packet', reason, {'heading'})
    evidence = [owner, choice, proof.caption, proof.related, proof.leaf, heading,
                leaf_projection(tree, 'Current eligible assessment.', reason)]
    paths = [ancestors(index, item) for item in evidence]
    common = next((key for key in paths[0] if all(key in path for path in paths[1:])), None)
    require(common is not None and index[common]['role'] not in STRUCTURAL, reason)
    # The current view must contain both separate branches. No visible child
    # can lend its identity through an invisible or editable intermediate.
    for item, path in zip(evidence, paths):
        require(all('VISIBLE' in index[key]['states'] and 'EDITABLE' not in index[key]['states']
                    for key in [item['id'], *path[:path.index(common) + 1]]), reason)
    return evidence, common


def visible_caption_path(tree, index, caption, *, shortlist):
    def checked(condition, detail):
        require(condition, publication_reason(shortlist, detail))

    path = [index[key] for key in ancestors(index, caption)]
    if all(row['role'] in STRUCTURAL or 'VISIBLE' in row['states'] for row in path):
        checked(all('EDITABLE' not in row['states'] for row in path), 'embedding-visibility')
        checked(all('VISIBLE' in row['states'] for row in path if row['role'] in DOCUMENT_ROLES),
                'document-visibility')
        return

    # Start at the original document rather than anchoring the four native
    # WebKit nodes to the frame. Tauri's default GTK box sits outside that
    # bridge. The projected path still retains every node up to the application.
    documents = [position for position, row in enumerate(path) if row['role'] in DOCUMENT_ROLES]
    checked(len(documents) == 1, 'embedding-shape')
    position = documents[0]
    embedded = path[position:]
    checked(len(embedded) >= 6, 'embedding-shape')
    document, pane, forward, host = embedded[:4]
    frame, application = embedded[-2:]
    layout = embedded[4:-2]
    roles = ('document web', 'scroll pane', 'filler', 'filler')
    checked(all(row['role'] == row['native_role'] == role
                for row, role in zip(embedded[:4], roles)), 'embedding-shape')
    checked(frame['role'] == frame['native_role'] and frame['role'] in ('frame', 'window')
            and application['role'] == application['native_role'] == 'application', 'embedding-shape')
    checked(len(layout) <= 1, 'embedding-layout-count')
    checked(all('EDITABLE' not in row['states'] for row in (*path[:position + 4], frame, application)),
            'embedding-visibility')
    checked({'VISIBLE', 'SHOWING'} <= document['states'], 'document-visibility')
    checked(all('VISIBLE' in row['states'] for row in path[:position])
            and {'VISIBLE', 'SHOWING'} <= frame['states'], 'embedding-visibility')
    owner, content = application.get('pid'), document.get('pid')
    checked(owner and content and owner != content and frame.get('pid') == host.get('pid') == owner
            and pane.get('pid') == forward.get('pid') == content, 'embedding-process')
    checked(tree[:2] == [application, frame] and frame['actual_parent'] == application['id'],
            'embedding-frame-parent')
    if layout:
        box = layout[0]
        checked(box['role'] == box['native_role'] == 'filler', 'embedding-layout-role')
        checked(box.get('pid') == owner, 'embedding-layout-process')
        checked(box['parent'] == box['actual_parent'] == frame['id'], 'embedding-layout-parent')
        checked({'VISIBLE', 'SHOWING'} <= box['states'], 'embedding-layout-visibility')
        checked(not values(box) and not box.get('description') and not box.get('label_ids')
                and not box.get('description_ids'), 'embedding-layout-content')
        checked(not box['states'] & {'ACTIVE', 'DEFUNCT', 'EDITABLE', 'FOCUSED', 'FOCUSABLE'},
                'embedding-layout-focus')
        checked(host['parent'] == host['actual_parent'] == box['id'] and host['position'] == 0
                and box.get('child_count') == 1
                and [row['id'] for row in tree if row['parent'] == box['id']] == [host['id']],
                'embedding-layout-children')
    checked(document['actual_parent'] == pane['id'], 'embedding-document-parent')
    checked(pane['position'] == 0, 'embedding-pane-position')
    checked(pane['actual_parent'] is not None and pane['actual_parent'] not in index, 'embedding-return-parent')
    for row, detail in ((host, 'embedding-host-content'), (forward, 'embedding-forward-content'),
                        (pane, 'embedding-pane-content')):
        checked(not values(row) and not row.get('description') and not row.get('label_ids')
                and not row.get('description_ids') and 'DEFUNCT' not in row['states'], detail)
    for container, child in ((host, forward), (forward, pane)):
        checked(container['parent'] == container['actual_parent'] and container.get('child_count') == 1
                and child['position'] == 0
                and [row['id'] for row in tree if row['parent'] == container['id']] == [child['id']], 'embedding-children')
        checked(not container['states'] & {'FOCUSED', 'FOCUSABLE', 'ACTIVE'}, 'embedding-focus')
    checked(not forward['states'] & {'SENSITIVE', 'ENABLED'}, 'embedding-interaction')


def caption_projection(tree, index, owner, choice, related, context, *, shortlist):
    reason = publication_reason(shortlist, 'caption-projection')
    view_reason = publication_reason(shortlist, 'enclosing-view')
    # A directly related native text leaf can still belong to a read-only
    # paragraph. Prove the whole projection instead of borrowing the leaf's
    # text from another paragraph or ignoring a conflicting wrapper.
    caption = related
    while caption['parent'] != owner['id'] and index[caption['parent']]['role'] in CAPTION_ROLES:
        caption = index[caption['parent']]
    members = []
    current = caption
    while True:
        require(current['role'] in CAPTION_ROLES and 'VISIBLE' in current['states']
                and (shortlist or 'SHOWING' in current['states']) and 'EDITABLE' not in current['states'], reason)
        content_reason = publication_reason(True, 'content-ancestry') if shortlist else view_reason
        require(nearest_item(tree, current, view_reason)['id'] == owner['id']
                and current['actual_parent'] == current['parent']
                and current.get('pid') == owner.get('pid'), content_reason)
        require(not caption_values(current) or caption_values(current) == {context}, reason)
        members.append(current)
        direct = [row for row in tree if row['parent'] == current['id']]
        if not direct:
            break
        require(len(direct) == 1, reason)
        require(direct[0]['position'] == 0, view_reason)
        current = direct[0]
    require(related in members and caption_values(current) == {context}, reason)
    require(caption['id'] not in ancestors(index, choice) and tree.index(current) < tree.index(choice), reason)
    member_ids = {row['id'] for row in members}
    require(all(row['id'] in member_ids for row in children(tree, owner)
                if row['role'] in CAPTION_ROLES and context in caption_values(row)
                and (not shortlist or (visible_readonly(row) and nearest_item(tree, row, view_reason)['id'] == owner['id']))), reason)
    if shortlist:
        content_reason = publication_reason(True, 'content-ancestry')
        path = [index[key] for key in ancestors(index, current)]
        documents = [position for position, row in enumerate(path) if row['role'] in DOCUMENT_ROLES]
        require(len(documents) == 1, publication_reason(True, 'document-count'))
        position = documents[0]
        require(all(visible_readonly(row) for row in path[:position]), content_reason)
        require(path[position]['role'] == path[position]['native_role'],
                publication_reason(True, 'document-native-role'))
        require({'VISIBLE', 'SHOWING'} <= path[position]['states'], publication_reason(True, 'document-visibility'))
    visible_caption_path(tree, index, current, shortlist=shortlist)
    return CaptionProof(caption, related, current)


def publication_caption(tree, choice, context, *, shortlist=False):
    view_reason = publication_reason(shortlist, 'enclosing-view')
    relation_reason = publication_reason(shortlist, 'relation')
    owner_reason = publication_reason(True, 'row-owner') if shortlist else view_reason
    owner = nearest_item(tree, choice, owner_reason)
    index = index_nodes(tree)
    require(visible_readonly(owner) and (shortlist or 'SHOWING' in owner['states']), owner_reason)
    # The visible text and the separate accessible description must both
    # identify this row. Neither one can replace the explicit relation.
    require(caption_words(choice.get('description', '')) == context,
            publication_reason(shortlist, 'description'))
    targets = choice.get('description_ids', ())
    require(len(targets) == 1 and targets[0] in index, relation_reason)
    related = index[targets[0]]
    require(related['role'] in CAPTION_ROLES and owner['id'] in ancestors(index, related)
            and nearest_item(tree, related, relation_reason)['id'] == owner['id']
            and related['id'] not in ancestors(index, choice)
            and choice['id'] not in ancestors(index, related), relation_reason)
    siblings = [row for row in tree if row['parent'] == owner['parent'] and row['role'] == 'list item']
    if not shortlist:
        require(siblings == [owner], view_reason)
    proof = caption_projection(tree, index, owner, choice, related, context, shortlist=shortlist)
    publication_context(tree, owner, choice, proof, shortlist=shortlist)
    return proof


def eligible_shortlist_choice(index, choice):
    path = [index[key] for key in ancestors(index, choice)]
    item = next((row for row in path if row['role'] == 'list item'), None)
    if item is None:
        return False
    ranked = index.get(item['parent'])
    if ranked is None or ranked['role'] != 'list' or ranked['name'] != RANKED_LIST_NAME:
        return False
    return all(visible_readonly(row) for row in path[:path.index(ranked) + 1])


def publication_control(tree, action, context, *, shortlist=False):
    reason = publication_reason(shortlist, 'choice')
    choices = [row for row in tree if row['role'] in BUTTON_ROLES and row['name'] == action and 'VISIBLE' in row['states']]
    if shortlist and len(choices) > 1:
        index = index_nodes(tree)
        eligible = [choice for choice in choices if eligible_shortlist_choice(index, choice)]
        if eligible:
            choices = eligible
        if len(choices) > 1:
            choices = [choice for choice in choices if caption_words(choice.get('description', '')) == context]
            require(bool(choices), publication_reason(shortlist, 'description'))
    require(len(choices) <= 1, reason)
    if choices:
        publication_caption(tree, choices[0], context, shortlist=shortlist)
    return choices


def activate_publication(journey, action, context, *, shortlist=False):
    choice_reason = publication_reason(shortlist, 'choice')
    activation = publication_reason(shortlist, 'activation')
    details = CAPTION_REFUSALS + CAMPAIGN_DOCUMENT_CHECKS + (CAMPAIGN_SHORTLIST_CHECKS if shortlist else ())
    refusals = tuple(publication_reason(shortlist, detail) for detail in details)

    def binding(tree, choice):
        owner = nearest_item(tree, choice, publication_reason(shortlist, 'row-owner' if shortlist else 'enclosing-view'))
        proof = publication_caption(tree, choice, context, shortlist=shortlist)
        evidence, common = publication_context(tree, owner, choice, proof, shortlist=shortlist)
        index = index_nodes(tree)
        return common, tuple(tuple((index[key]['id'], index[key]['parent'], index[key]['actual_parent'],
                                    index[key]['position'], index[key]['role'], index[key]['native_role'], index[key].get('pid'))
                                   for key in [node['id'], *ancestors(index, node)]) for node in evidence)

    def observe(tree, view):
        choices = publication_control(tree, action, context, shortlist=shortlist)
        if choices:
            return binding(tree, choices[0])

    original = journey.wait(observe, choice_reason, preserve=refusals)

    def pinned(tree):
        try:
            choices = publication_control(tree, action, context, shortlist=shortlist)
            require(len(choices) == 1 and binding(tree, choices[0]) == original, activation)
        except WindowFailure as error:
            if error.reason in refusals:
                raise WindowFailure(activation) from None
            raise
        return choices

    if shortlist:
        deadline = time.monotonic() + 35
        for index in range(90):
            require(time.monotonic() < deadline, activation)
            tree, view = journey.snapshot()
            choice = unique(pinned(tree), activation)
            proof = publication_caption(tree, choice, context, shortlist=True)
            if in_view(choice, view) and in_view(proof.leaf, view):
                break
            left, top, _, height = view
            journey.owned_keyboard()
            rect = proof.leaf['rect']
            require(rect and rect[3] > 0, activation)
            direction = '4' if rect[1] < top else '5'
            command('xdotool', 'mousemove', str(left + 8), str(top + height // 2),
                    'click', direction, reason=activation)
            time.sleep(.15)
        else:
            raise WindowFailure(activation)

    def witness(tree, choice, view):
        proof = publication_caption(tree, choice, context, shortlist=shortlist)
        owner = nearest_item(tree, choice, activation)
        return in_view(proof.leaf, view) and (not shortlist or 'SHOWING' in owner['states'])

    journey.activate(action, activation, selector=pinned, verified=True, witness=witness)


@contextmanager
def draft_refusal(reason, *, preserve=()):
    try:
        yield
    except WindowFailure as error:
        if (error.reason not in preserve
                and error.reason in {'campaign-control', 'campaign-input', 'campaign-focus'} | DRAFT_ENTRY_REASONS):
            raise campaign_failure(reason) from None
        raise


def ready_packet_entry(tree):
    reason = 'campaign-draft-packet-control'
    with draft_refusal(reason):
        heading, rows = scoped_after(tree, 'Prepare documents', reason)
        intro = leaf_projection(tree, PACKET_INTRO, reason, within=rows)
        action = unique(named_buttons(tree, PREPARE_MATERIAL), reason)
        require(action in rows and tree.index(heading) < tree.index(intro) < tree.index(action)
                and action['native_role'] in BUTTON_ROLES and (AVAILABLE - {'SHOWING'}) <= action['states'],
                reason)
        return [action]


def choose_publication(journey, scope):
    shortlist_context = f'{GOAL} · Employer unknown · {SOURCE_URL}'
    require(scope['publication']['sourceUrl'] == SOURCE_URL and scope['publication']['title'] == ROLE, 'campaign-shortlist-identity')
    journey.retain_document()
    journey.read('Campaign shortlist', roles={'heading'}, reason='campaign-shortlist-ready')
    activate_publication(journey, 'Prepare application', shortlist_context, shortlist=True)
    journey.read('Campaign document packet', roles={'heading'}, reason='campaign-picker-ready')
    journey.read('Current eligible assessment.', reason='campaign-picker-ready')
    activate_publication(journey, 'Review documents for this vacancy', f'{ROLE} · greenhouse / synthetic / 42')
    journey.read('Prepare documents', roles={'heading'}, reason='campaign-picker-activation')
    journey.mark('campaign-publication-selected')
    with draft_tree('packet'):
        journey.activate(PREPARE_MATERIAL, 'campaign-draft-packet-control', selector=ready_packet_entry,
                         retain=True, focus_reason='campaign-draft-packet-focus')


def material_review_groups(tree, inputs):
    reason = 'campaign-draft-review-evidence'
    heading, rows = scoped_after(tree, 'Review draft text', reason)
    expected = [f'{ROLE} · greenhouse / synthetic / 42',
                'Document language: en. Selected text is not translated.', ROLE, 'Verified opportunity']
    for fact in inputs.facts:
        expected.extend([fact['contribution'], f"Confirmed fact · {fact['source']} · Revision {fact['revision']}"])
    leaves = [leaf_projection(tree, item, reason, within=rows) for item in expected]
    positions = [tree.index(leaf) for leaf in leaves]
    require(positions == sorted(set(positions)), reason)
    return [[heading], *[[leaf] for leaf in leaves]]


def review_takeover_groups(tree, inputs):
    groups = material_review_groups(tree, inputs)
    reason = 'campaign-draft-takeover-review'
    _, rows = scoped_after(tree, 'Review draft text', reason)
    review_id, _ = pattern_leaf(tree, re.compile('Review ID: ' + ID), reason, within=rows)
    require(tree.index(groups[-1][0]) < tree.index(review_id), reason)
    control_reason = 'campaign-draft-takeover-control'
    held_reason = 'campaign-draft-takeover-held'
    with draft_refusal(control_reason, preserve=(held_reason,)):
        choices = named_buttons(tree, 'Take over editing')
        if not choices:
            require(not any(row in rows for row in named_buttons(tree, 'Check saved CV draft status')), held_reason)
        action = unique(choices, control_reason)
        require(action['native_role'] in BUTTON_ROLES, control_reason)
    require(action in rows and tree.index(review_id) < tree.index(action), reason)
    require((AVAILABLE - {'SHOWING'}) <= action['states'], held_reason)
    return [*groups, [review_id], [action]]


@contextmanager
def draft_tree(stage):
    """Report the last task boundary without disclosing any form contents."""
    try:
        yield
    except WindowFailure as error:
        if error.reason == 'campaign-tree':
            raise campaign_failure('campaign-draft-' + stage + '-tree') from None
        raise


def material_form(tree, inputs, *, allow_loading=False):
    reason = 'campaign-draft-material-arrival'
    with draft_refusal(reason):
        title = leaf_projection(tree, 'Prepare a document', reason, {'heading'})
        form = leaf_projection(tree, MATERIAL_FORM, reason, {'heading'})
        index = index_nodes(tree)
        require(title['parent'] in ancestors(index, form) and tree.index(title) < tree.index(form), reason)
        require(not named_buttons(tree, PREPARE_MATERIAL), reason)
        action = unique(named_buttons(tree, 'Review draft text'), reason)
        form_context(tree, action, MATERIAL_FORM)
        require(action['native_role'] in BUTTON_ROLES and not {'ENABLED', 'SENSITIVE'} <= action['states'], reason)
        fields = children(tree, index[form['parent']])
        boxes = [row for row in fields if row['role'] in CHECKBOXES and 'VISIBLE' in row['states']]
        waiting = 'Loading confirmed facts and saved sources…'
        if any(waiting in values(row) for row in tree):
            progress = leaf_projection(tree, waiting, reason)
            require(allow_loading and progress in fields and not boxes
                    and tree.index(form) < tree.index(progress) < tree.index(action), reason)
            for label, roles in ((LANGUAGE, ENTRIES), ('Document type', SELECTS)):
                control = unique([row for row in fields if row['role'] in roles and row['name'] == label
                                  and 'VISIBLE' in row['states']], reason)
                require(not {'ENABLED', 'SENSITIVE'} & control['states'], reason)
            return None

        language = unique(named_input(tree, LANGUAGE, ENTRIES), reason)
        kind = unique(named_input(tree, 'Document type', SELECTS), reason)
        require(language['text'] == '' and observed_option(tree, kind, 'Cover letter'), reason)
        require(len(boxes) == len(inputs.facts) == 2, reason)
        for fact, box in zip(inputs.facts, boxes):
            name = f"{fact['contribution']} · Source: {fact['source']}"
            require(unique(named_input(tree, name, CHECKBOXES), reason) == box and 'CHECKED' not in box['states'], reason)
        for control in (language, kind, *boxes):
            form_context(tree, control, MATERIAL_FORM)
            require((AVAILABLE - {'SHOWING'}) <= control['states'] and 'DEFUNCT' not in control['states'], reason)
        order = [tree.index(row) for row in (form, language, kind, *boxes, action)]
        require(order == sorted(set(order)), reason)
    return [[title], [form]]


def review_material(journey, inputs):
    with draft_tree('form'):
        first = journey.material_entry(inputs)
        journey.scan(lambda tree: material_form(tree, inputs), 'campaign-draft-material-arrival', first=first)
        with draft_refusal('campaign-draft-form'):
            journey.text(LANGUAGE, 'en', heading=MATERIAL_FORM)
            journey.select_last('Document type', 'CV variant', heading=MATERIAL_FORM)
            for fact in inputs.facts:
                journey.check_fact(f"{fact['contribution']} · Source: {fact['source']}")

    reason = 'campaign-draft-review-action'

    def selected_form(tree):
        with draft_refusal(reason):
            language = unique(named_input(tree, LANGUAGE, ENTRIES), reason)
            kind = unique(named_input(tree, 'Document type', SELECTS), reason)
            for control in (language, kind):
                form_context(tree, control, MATERIAL_FORM)
            require(language['text'] == 'en' and observed_option(tree, kind, 'CV variant'), reason)
            required = []
            for fact in inputs.facts:
                checkbox = unique(named_input(tree, f"{fact['contribution']} · Source: {fact['source']}", CHECKBOXES), reason)
                form_context(tree, checkbox, MATERIAL_FORM)
                require('CHECKED' in checkbox['states'], reason)
                required.append(checkbox)
            action = unique(named_buttons(tree, 'Review draft text'), reason)
            form_context(tree, action, MATERIAL_FORM)
            positions = [tree.index(row) for row in (language, kind, *required, action)]
            require(positions == sorted(set(positions)) and action['native_role'] in BUTTON_ROLES
                    and (AVAILABLE - {'SHOWING'}) <= action['states'], reason)
            return [action]

    with draft_tree('review'):
        journey.activate('Review draft text', reason, selector=selected_form, retain=True)
    reviewed_binding = None
    refusals = ('campaign-draft-review-evidence', 'campaign-draft-takeover-control',
                'campaign-draft-takeover-held', 'campaign-draft-takeover-review')

    def reviewed_groups(tree):
        nonlocal reviewed_binding
        groups = review_takeover_groups(tree, inputs)
        review_id, action = groups[-2][0], groups[-1][0]
        binding = values(review_id), control_binding(tree, review_id), control_binding(tree, action)
        if reviewed_binding is None:
            reviewed_binding = binding
        require(binding == reviewed_binding, 'campaign-draft-takeover-review')
        return groups

    # On a compact display the action can be below the final reviewed fact.
    # Position it before focus, then leave the view alone after pressing Return.
    with draft_tree('review'):
        journey.scan(reviewed_groups, 'campaign-draft-takeover-position', settle_last=True, preserve=refusals)
    with draft_tree('takeover'):
        journey.activate('Take over editing', 'campaign-draft-takeover-control',
                         selector=lambda tree: reviewed_groups(tree)[-1],
                         retain=True, focus_reason='campaign-draft-takeover-focus', preserve=refusals)
        journey.read('Campaign CV draft', roles={'heading'}, reason='campaign-draft-editor-arrival')
    journey.mark('campaign-draft-created')


def pattern_leaf(tree, pattern, reason, *, within=None):
    index = index_nodes(tree)
    matches = []
    for row in (tree if within is None else within):
        value = values(row)
        if row['role'] in VALUES and len(value) == 1 and pattern.fullmatch(next(iter(value))) and 'VISIBLE' in row['states']:
            matches.append(row)
    require(bool(matches) and all(parent['id'] in ancestors(index, child) for parent, child in zip(matches, matches[1:])), reason)
    return matches[-1], next(iter(values(matches[-1])))


def draft_groups(tree, inputs, ordinal, reverse=False, *, original=False):
    def failure(stage):
        return 'campaign-draft-original-' + stage if original else 'campaign-draft'

    title = leaf_projection(tree, 'Campaign CV draft', failure('heading'), {'heading'})
    opportunity = leaf_projection(tree, f'Goal {GOAL} · Opportunity greenhouse / synthetic / 42', failure('opportunity'))
    revision, _ = pattern_leaf(tree, re.compile(fr'Revision {ordinal} · Local editor · Saved .+'), failure('revision'))
    reason = failure('facts')
    facts_heading = leaf_projection(tree, 'Fact sections', reason, {'heading'})
    index = index_nodes(tree)
    candidates = [row for row in tree[tree.index(facts_heading) + 1:] if row['role'] == 'list']
    require(bool(candidates), reason)
    owner = candidates[0]
    items = [row for row in children(tree, owner) if row['role'] == 'list item']
    require(len(items) == 2 and not any(other['id'] in ancestors(index, item) for item in items for other in items), reason)
    output = [[title], [opportunity], [revision], [facts_heading]]
    for item, fact in zip(items, reversed(inputs.facts) if reverse else inputs.facts):
        rows = children(tree, item)
        text = leaf_projection(tree, fact['contribution'], reason, VALUES - {'heading'}, within=rows)
        caption = leaf_projection(tree, f"Confirmed source · {fact['source']} · Revision {fact['revision']}", reason, within=rows)
        output.append([text, caption])
    if original:
        positions = [tree.index(row) for group in output for row in group]
        require(positions == sorted(set(positions)), failure('order'))
    return output


def saved_file_identity(tree):
    _, heading, rows = original_file_scope(tree, 'campaign-draft-original-file-heading')
    filename = leaf_projection(tree, FILENAME, 'campaign-draft-original-file-name', within=rows)
    version_row, version = pattern_leaf(tree, re.compile('Saved file version ' + ID),
                                        'campaign-draft-original-file-version', within=rows)
    length_row, length = pattern_leaf(tree, re.compile(r'Revision 1 · [1-9][0-9]{0,8} bytes'),
                                      'campaign-draft-original-file-length', within=rows)
    version = version.removeprefix('Saved file version ')
    byte_length = int(length.split(' · ')[1].removesuffix(' bytes'))
    require(tree.index(filename) < tree.index(version_row) < tree.index(length_row)
            and 0 < byte_length <= 512 * 1024, 'campaign-draft-original-file-evidence')
    return version, byte_length, rows, [[heading], [filename], [version_row], [length_row]]


def saved_file(tree):
    version, byte_length, _, groups = saved_file_identity(tree)
    reason = 'campaign-draft-original-file-inspect'
    with draft_refusal(reason):
        receipt, rows = saved_receipt_scope(tree, version, reason)
        inspect = unique(named_buttons(tree, action_label('Inspect exported CV', version)), reason)
        require(inspect in rows and receipt_child(inspect, receipt)
                and tree.index(groups[-1][0]) < tree.index(receipt) < tree.index(inspect), reason)
    return version, byte_length, [*groups, [inspect]]


def save_original(journey, inputs):
    journey.after_draft = True
    journey.scan(lambda tree: draft_groups(tree, inputs, 1, original=True), 'campaign-draft-original-position',
                 preserve=ORIGINAL_SAVE_REASONS)
    review_deadline = journey.activate('Review CV file', 'campaign-draft-original-review-control', retain=True,
                                       focus_reason='campaign-draft-original-review-focus', arrival='review')
    reviewed = journey.arrival_snapshot(review_deadline, 'review')
    review_reason = 'campaign-draft-original-review-arrival'

    def reviewed_groups(tree):
        draft_groups(tree, inputs, 1, original=True)
        _, _, rows = original_file_scope(tree, review_reason)
        text = leaf_projection(tree, REVIEWED_FILE, review_reason, within=rows)
        button = unique(named_buttons(tree, REVIEWED_SAVE), 'campaign-draft-original-save-control')
        require(button in rows and tree.index(text) < tree.index(button), review_reason)
        return [[text]]

    journey.scan(reviewed_groups, review_reason, first=reviewed, arrival=review_deadline)
    save_deadline = journey.activate(REVIEWED_SAVE, 'campaign-draft-original-save-control', retain=True,
                                     focus_reason='campaign-draft-original-save-focus', arrival='save')
    reason = 'campaign-draft-original-file-evidence'
    saved = journey.arrival_snapshot(save_deadline, 'save')
    version, byte_length, _ = saved_file(saved[0])

    def groups(tree):
        draft_groups(tree, inputs, 1, original=True)
        actual_version, actual_length, result = saved_file(tree)
        require((actual_version, actual_length) == (version, byte_length), reason)
        return result

    journey.scan(groups, reason, first=saved, arrival=save_deadline)
    journey.mark('campaign-file-saved')
    journey.after_draft = False
    return version, byte_length


def file_detail_groups(tree, file, comparing=False):
    reason = 'campaign-file'
    version = file.document.version
    status = leaf_projection(tree, file_confirmation(version), reason)
    control = unique(named_buttons(tree, action_label('Back to file check' if comparing else 'Compare saved text', version)), reason)
    lineage = file.lineage['lineage']
    expected = [('Size', f'{file.document.size} bytes'), ('SHA-256', file.document.digest),
                ('Save-time lineage', 'Saved from a reviewed CV draft'), ('Draft', lineage['draftId']),
                ('Saved revision and export claim', lineage['revisionId']), ('Original review', lineage['root']['operationId']),
                ('Original review digest', lineage['root']['reviewDigest']), ('Exported review digest', lineage['exportedReview']['reviewDigest'])]
    return [[status], [control], *detail_pairs(tree, 'Confirmed file details', expected, reason, version=version)]


def inspect_reason(stage):
    return 'campaign-draft-original-inspect-' + stage


@contextmanager
def inspect_refusal(stage):
    try:
        yield
    except WindowFailure as error:
        if error.reason in LIVE_INSPECT_REASONS or error.reason == 'window-identity':
            raise
        raise campaign_failure(inspect_reason(stage)) from None


def live_file_groups(tree, file, observed, matches, reason):
    version, length, _, heading_groups = saved_file_identity(tree)
    require((version, length) == (file.document.version, file.document.size)
            and heading_groups[0][0]['id'] == observed.file_title[-1], reason)
    index = index_nodes(tree)
    receipt, rows = saved_receipt_scope(tree, version, reason)
    require(control_binding(tree, receipt) == observed.receipt_binding, reason)
    resulting = {kind: index.get(path[-1][-1]) for kind, (_, path, _) in matches.items()}
    require(all(resulting.values()), reason)
    title = heading_groups[0][0]
    for kind, row in resulting.items():
        path = observed.projected_path(index, title['parent'], row)
        require(observed.relative_path(path, title['position']) == observed.relative_path(
            matches[kind][1], observed.file_title[0]), reason)
    back, outcome, compare = (resulting[kind] for kind in ('back', 'outcome', 'compare'))
    panel = receipt['id']
    require(all(row in rows and receipt_child(row, receipt) and 'VISIBLE' in row['states']
                for row in resulting.values())
            and back['name'] == action_label('Back', version) and outcome['name'] == file_confirmation(version), reason)
    groups = file_detail_groups(tree, file)
    status = groups[0][0]
    require(groups[1][0] == compare and (status == outcome or outcome['id'] in ancestors(index, status))
            and tree.index(back) < tree.index(outcome) <= tree.index(status) < tree.index(compare)
            and all(panel in ancestors(index, row) for group in groups[2:] for row in group), reason)
    return groups


def inspect_live_file(journey, file, current):
    control, focus = inspect_reason('control'), inspect_reason('focus')

    def saved_action(tree):
        version, length, groups = saved_file(tree)
        require((version, length) == (file.document.version, file.document.size), control)
        receipt, _ = saved_receipt_scope(tree, version, control)
        _, _, rows = original_file_scope(tree, control, receipt_version=version)
        require(not any(row['native_role'] in SAVED_GROUP_ROLES | set(BUTTON_ROLES)
                        and 'VISIBLE' in row['states']
                        and row['name'].startswith(('File confirmed · ', 'Unconfirmed · ', 'Checking the saved file… ',
                                                    'Compare saved text · ', f'Back · {FILENAME}'))
                        for row in rows), control)
        return groups[-1][0], tuple(control_binding(tree, node) for node in (receipt, *(group[0] for group in groups)))

    previous = journey.after_draft
    journey.after_draft = 'inspect'
    try:
        with inspect_refusal('control'):
            tree, _ = journey.snapshot()
            _, baseline = saved_action(tree)

        def selector(tree):
            candidate, binding = saved_action(tree)
            require(binding == baseline, focus)
            return [candidate]

        with inspect_refusal('focus'):
            expected = journey.focus(selector, focus, verified=True)
            tree, view = journey.snapshot()
            chosen = selector(tree)[0]
            focused = focus_leaf(tree)
            require(focused is not None and chosen['id'] == expected['id'] == focused['id']
                    and AVAILABLE <= chosen['states'] and in_view(chosen, view), focus)
            observed = LiveInspectArrival(journey, tree, chosen, file)
            require(current(), control)
            journey.app.active()
            with observed.observe():
                journey.key('Return')
                matches = observed.wait()
            observed.budget('teardown')

        with inspect_refusal('read'):
            reason = inspect_reason('read')
            first = journey.arrival_snapshot(observed.deadline, 'inspect')
            live_file_groups(first[0], file, observed, matches, reason)
            expected_focus = [path[-1][-1] for kind, (_, path, _) in matches.items() if kind in ('back', 'outcome')]
            focused = focus_leaf(first[0])
            require(focused is not None and focused['id'] in expected_focus, reason)
        with inspect_refusal('position'):
            reason = inspect_reason('position')
            journey.scan(lambda tree: live_file_groups(tree, file, observed, matches, reason),
                         reason, first=first, arrival=observed.deadline)
        return observed, matches
    finally:
        journey.after_draft = previous


def comparison_groups(tree, file, inputs):
    reason = 'campaign-comparison'
    groups = file_detail_groups(tree, file, True)
    status = leaf_projection(tree, MATCHES, reason)
    heading = leaf_projection(tree, 'Text sources', reason, {'heading'})
    require(tree.index(groups[0][0]) < tree.index(groups[1][0]) < tree.index(status) < tree.index(heading), reason)
    area = tree[tree.index(status) + 1:tree.index(heading)]
    owner = unique([row for row in area if row['role'] == 'list'], reason)
    expected = [(ROLE, 'Opportunity'), *[(fact['contribution'], f'Profile fact {n}') for n, fact in enumerate(inputs.facts, 1)]]
    passages = paragraph_groups(tree, owner, expected)
    pairs = []
    for number, fact in enumerate(inputs.facts, 1):
        pairs.extend([(f'Profile fact {number}', fact['id']), ('Fact revision', fact['revision'])])
    return [*groups, [status], [heading], *passages,
            *detail_pairs(tree, 'Text sources', pairs, reason, version=file.document.version)]



def draft_comparison_expectation(file, inputs):
    reason = 'campaign-comparison'
    facts = tuple(inputs.facts)
    order = [{'id': fact['id'], 'revision': fact['revision']} for fact in facts]
    require(len(facts) == 2 and len({fact['id'] for fact in facts}) == 2
            and len({fact['contribution'] for fact in facts}) == 2
            and file.original_revision['ordinal'] == 1 and file.original_revision['order'] == order
            and file.later_revision is not None and file.later_revision['ordinal'] == 2
            and file.later_revision['order'] == list(reversed(order)), reason)
    summary = f"2 sections changed · Revision {file.later_revision['ordinal']}"
    return summary, [(f'Saved Word · Paragraph {number + 2}', fact['contribution'],
                     f'Current draft · Paragraph {3 - number}', fact['contribution'])
                    for number, fact in enumerate(facts)]


def draft_comparison_groups(tree, file, inputs):
    reason = 'campaign-comparison'
    summary, expected = draft_comparison_expectation(file, inputs)
    scope = 'Only saved text and order are compared. Unsaved edits and page layout are excluded.'
    earlier = f'Saved Word · {FILENAME} · Version {file.document.version}'
    index = index_nodes(tree)
    summary_node = leaf_projection(tree, summary, reason)
    owner = unique([row for row in tree if row['role'] in ('panel', 'section', 'grouping', 'group')
                    and row['name'] == summary and 'VISIBLE' in row['states']
                    and row['id'] in ancestors(index, summary_node)], reason)
    close = unique(named_buttons(tree, action_label('Close comparison', file.document.version)), reason)
    require(close['parent'] == owner['parent'] and tree.index(close) < tree.index(owner)
            and (AVAILABLE - {'SHOWING'}) <= close['states'], reason)
    # WebKit may expose the labelled paragraph itself or its deepest text leaf.
    # A reported label relation must stay with this same named result.
    lineage = {summary_node['id'], *ancestors(index, summary_node)}
    labels = owner.get('label_ids', ())
    require(not labels or (len(labels) == 1 and labels[0] in lineage and labels[0] != owner['id']
                           and values(index[labels[0]]) == {summary}), reason)
    area = children(tree, owner)
    require(not any(row['role'] in (*BUTTON_ROLES, *CHECKBOXES, 'entry') or 'EDITABLE' in row['states']
                    for row in area), reason)
    headings = [row for row in area if row['role'] == 'heading' and 'VISIBLE' in row['states']]
    require(len(headings) == len(expected) and all(values(row) == {'Order changed'} for row in headings)
            and not any(first['id'] in ancestors(index, second) for first in headings for second in headings if first != second), reason)
    begins = [area.index(row) for row in headings]

    def exact_leaves(rows, words):
        leaves = [leaf_projection(tree, word, reason, within=rows) for word in words]
        positions = [rows.index(row) for row in leaves]
        require(positions == sorted(set(positions)), reason)
        for row in rows:
            if 'VISIBLE' not in row['states'] or not values(row):
                continue
            # Nested accessibility wrappers may repeat their one actual text
            # leaf, but unrelated words in either column invalidate the pair.
            if row['role'] in VALUES:
                require(any(values(row) == {word} and (row == leaf or row['id'] in ancestors(index, leaf)
                             or leaf['id'] in ancestors(index, row)) for word, leaf in zip(words, leaves)), reason)
            elif not children(tree, row):
                require(False, reason)
        return [[item] for item in leaves]

    groups = [[close], *exact_leaves(area[:begins[0]], (summary, earlier, scope))]
    for number, (heading, words) in enumerate(zip(headings, expected)):
        end = begins[number + 1] if number + 1 < len(begins) else len(area)
        groups.append([heading])
        rows = area[begins[number] + 1:end]
        current_label = leaf_projection(tree, words[2], reason, within=rows)
        label_chain = {current_label['id'], *ancestors(index, current_label)}
        boundary = min(position for position, row in enumerate(rows) if row['id'] in label_chain
                       and row['role'] in VALUES and values(row) == {words[2]})
        groups.extend(exact_leaves(rows[:boundary], words[:2]))
        groups.extend(exact_leaves(rows[boundary:], words[2:]))
    return groups


def draft_comparison_returned(tree, view, file, expected=None):
    version = file.document.version
    obsolete = {f"2 sections changed · Revision {file.later_revision['ordinal']}",
                f'Saved Word · {FILENAME} · Version {version}',
                'Only saved text and order are compared. Unsaved edits and page layout are excluded.',
                'Order changed', 'Saved Word · Paragraph 2', 'Saved Word · Paragraph 3',
                'Current draft · Paragraph 2', 'Current draft · Paragraph 3'}
    if any(obsolete & values(row) for row in tree):
        return False
    if any(named_buttons(tree, action_label(action, version)) for action in ('Close comparison', 'Cancel comparison')):
        return False
    controls = named_buttons(tree, action_label('Compare with current draft', version))
    if len(controls) != 1:
        return False
    control = controls[0]
    focused = focus_leaf(tree)
    return (focused is not None and focused['id'] == control['id'] and (expected is None or control['id'] == expected)
            and in_view(control, view) and AVAILABLE <= control['states'])


def compare_current_draft(journey, workspace, file, inputs):
    reason = 'campaign-comparison'
    version = file.document.version
    draft_comparison_expectation(file, inputs)
    before = workspace.snapshot()
    journey.activate(action_label('Compare with current draft', version), reason, reverse=True)
    # Compare remains a distinct action. The prior approved-word reader has
    # already been opened, and its complete ordered evidence must survive.
    journey.scan(lambda tree: [*draft_comparison_groups(tree, file, inputs), *comparison_groups(tree, file, inputs)], reason)
    require(workspace.snapshot() == before, reason)
    journey.mark('cold-draft-comparison-confirmed')
    close_owner = []

    def retain(tree, control, view):
        close_owner.append(control['id'])
        return True

    journey.activate(action_label('Close comparison', version), reason, reverse=True, witness=retain)
    require(len(close_owner) == 1, 'campaign-focus')
    # Observe the actual returned focus before any scan, Tab or scroll.
    journey.wait(lambda tree, view: draft_comparison_returned(tree, view, file, close_owner[0]), 'campaign-focus')
    journey.scan(lambda tree: comparison_groups(tree, file, inputs), reason)
    require(workspace.snapshot() == before, reason)
    journey.mark('cold-draft-comparison-closed')


def inspect_and_compare(journey, file, inputs, prefix, *, keep_open=False, current=None):
    version = file.document.version
    comparison = 'campaign-comparison'
    if prefix == 'live':
        require(current is not None, inspect_reason('control'))
        observed, matches = inspect_live_file(journey, file, current)

        def compare_action(tree):
            return live_file_groups(tree, file, observed, matches, comparison)[1]

        def compared(tree):
            groups = comparison_groups(tree, file, inputs)
            receipt, _ = saved_receipt_scope(tree, version, comparison)
            index = index_nodes(tree)
            back = unique(named_buttons(tree, action_label('Back', version)), comparison)
            require(control_binding(tree, receipt) == observed.receipt_binding
                    and back['id'] == observed.chosen['id'] and receipt_child(back, receipt)
                    and groups[1][0]['id'] == matches['compare'][1][-1][-1]
                    and receipt_child(groups[1][0], receipt)
                    and all(receipt['id'] in ancestors(index, row) for group in groups for row in group), comparison)
            return groups

        def return_action(tree):
            return compared(tree)[1]

    else:
        journey.activate(action_label('Inspect exported CV', version), 'campaign-file')
        journey.scan(lambda tree: file_detail_groups(tree, file), 'campaign-file')
        compare_action = return_action = None

        def compared(tree):
            return comparison_groups(tree, file, inputs)

    journey.mark(prefix + '-file-confirmed')
    journey.activate(action_label('Compare saved text', version), comparison, selector=compare_action)
    journey.scan(compared, comparison)
    journey.mark(prefix + '-original-text-compared')
    if not keep_open:
        journey.activate(action_label('Back to file check', version), comparison, reverse=True, selector=return_action)


def inspection_message(file, state):
    return f'{state} · {FILENAME} · Version {file.document.version}'


def check_record(journey, file, expected):
    journey.activate(action_label('Check inspection record', file.document.version), 'campaign-setup')
    message = inspection_message(file, expected)
    detail = ('Inspection records have not been set up for this workspace. '
              'Setting them up here supports recording required passages for each saved version. '
              'Earlier inspection records keep their original capabilities.'
              if expected == 'Setup available' else 'No inspection attempt is recorded for this version.')
    journey.read(f'{message}. {detail} Page inspection is unavailable.', reason='campaign-setup')


def setup_record(journey, workspace, file):
    reason = 'campaign-setup'
    version = file.document.version
    baseline = workspace.snapshot()
    check_record(journey, file, 'Setup available')
    require(workspace.snapshot() == baseline, reason)
    journey.mark('setup-available')
    for action in ('Cancel', 'Confirm setup'):
        journey.activate(action_label('Set up inspection records', version), reason)
        message = inspection_message(file, 'Set up inspection records')
        journey.read(f'{message}. Workspace location · {workspace.root}. This establishes one local workspace record '
                     'with support for confirming required passages. Page inspection is unavailable.', reason=reason)
        require(workspace.snapshot() == baseline, reason)
        journey.activate(action_label(action, version), reason)
        if action == 'Cancel':
            message = inspection_message(file, 'Setup cancelled')
            journey.read(f'{message}. The setup confirmation was withdrawn. Page inspection is unavailable. Choose Check inspection record to check this version.', reason=reason)
            require(workspace.snapshot() == baseline, reason)
            journey.mark('setup-cancelled')
            check_record(journey, file, 'Setup available')
            require(workspace.snapshot() == baseline, reason)
    message = inspection_message(file, 'Inspection records were set up')
    journey.read(f'{message}. Page inspection is unavailable. Choose Check inspection record to check this version.', reason=reason)
    generation, settled = workspace.setup(baseline, file)
    journey.mark('setup-confirmed')
    check_record(journey, file, 'Uninspected')
    require(workspace.snapshot() == settled, reason)
    journey.mark('inspection-uninspected')
    return generation


def later_order(journey, file, inputs):
    journey.activate(action_label('Back', file.document.version), 'campaign-file', reverse=True)
    fact = inputs.facts[1]
    name = f"Move up {fact['contribution']}"
    def move(tree):
        choices = named_buttons(tree, name)
        if choices:
            owner = nearest_item(tree, choices[0])
            leaf_projection(tree, f"Confirmed source · {fact['source']} · Revision {fact['revision']}", 'campaign-draft', within=children(tree, owner))
        return choices
    journey.activate(name, 'campaign-draft', selector=move, reverse=True)
    journey.scan(lambda tree: draft_groups(tree, inputs, 1, True), 'campaign-draft')
    journey.activate('Save order', 'campaign-draft')
    journey.scan(lambda tree: draft_groups(tree, inputs, 2, True), 'campaign-draft')
    journey.mark('later-draft-saved')


def reference_cue(value):
    """The short ending, or whole reference, which History puts in a saved review's name."""
    endings = [f'ending {re.escape(value[-size:])}' for size in range(4, len(value))]
    return '(?:' + '|'.join([*endings, re.escape(value)]) + ')'


def history_rows(tree, document):
    """The History action for this recorded CV, proved by the full references listed beside it."""
    reason = 'campaign-history'
    # ROLE is short enough for History to name it in full.
    name = re.compile(fr'Open CV review · {re.escape(ROLE)} · File recorded(?: · (?:Original|Different) section order)?'
                      fr' · Version {reference_cue(document.version)}(?: · Review {reference_cue(document.operation)})?'
                      fr' · {re.escape(FILENAME)}')
    lines = (f'File version {document.version}', f'Review ID {document.operation}', f'CV variant · {ROLE}',
             f'Filename {FILENAME}', 'Source greenhouse / synthetic / 42')
    result = []
    for choice in tree:
        if choice['role'] not in BUTTON_ROLES or 'VISIBLE' not in choice['states'] or not name.fullmatch(choice['name']):
            continue
        beside = [row for row in children(tree, nearest_item(tree, choice, reason))
                  if row['role'] in VALUES and 'VISIBLE' in row['states']]
        if all(any(values(row) == {line} for row in beside) for line in lines):
            result.append(choice)
    require(len(result) <= 1, reason)
    return result


def cold_history(journey, workspace, file, inputs):
    open_goal(journey)
    journey.activate('Open agent session', 'campaign-history')
    journey.activate('Back to goal', 'campaign-history')
    journey.read(GOAL, roles={'heading'}, reason='campaign-history')
    journey.activate('Document review history', 'campaign-history')
    journey.read('Document review history', roles={'heading'}, reason='campaign-history')
    document = file.document
    journey.activate('Open CV review', 'campaign-history', selector=lambda tree: history_rows(tree, document))
    journey.read(ROLE, roles={'heading'}, reason='campaign-history')
    journey.read(f'Saved document version: {document.version} · {FILENAME}',
                 f'{ROLE} · greenhouse / synthetic / 42', f'Review ID: {document.operation}',
                 f'{FILENAME} · CV · {document.digest}', reason='campaign-history')
    journey.mark('cold-original-review-selected')
    baseline = workspace.snapshot()
    inspect_and_compare(journey, file, inputs, 'cold', keep_open=True)
    compare_current_draft(journey, workspace, file, inputs)
    # Close restored Compare with current draft, followed by the approved
    # reader's Back control in native forward traversal order.
    journey.activate(action_label('Back to file check', document.version), 'campaign-comparison')
    check_record(journey, file, 'Uninspected')
    require(workspace.snapshot() == baseline, 'campaign-history')
    journey.mark('cold-inspection-uninspected')
    journey.activate(action_label('Back', document.version), 'campaign-history', reverse=True)
    journey.activate('Back to goal', 'campaign-history')
