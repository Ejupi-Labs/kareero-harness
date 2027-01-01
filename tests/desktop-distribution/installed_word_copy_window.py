"""Drive the original saved Campaign packet and its local Word copy controls."""

from collections import deque
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass
import re
import time

import installed_campaign_cv_window as cv
import installed_word_folder as gtk
from installed_workspace_window import MAX_TEXT, WindowFailure, in_view


PRE_PACKET_REASONS = frozenset(f'word-copy-{stage}-{detail}'
    for stage in ('draft-back', 'preparation-back', 'review-documents', 'save-packet')
    for detail in ('unreached', 'unavailable', 'lost'))
LIBRARY_REASONS = frozenset('word-copy-library-' + phase for phase in (
    'heading', 'file', 'caption', 'checkbox', 'selection', 'cv',
    'role-group', 'role-group-unchecked-present', 'role-group-checked-missing', 'role-group-checked-duplicate',
    'role-group-scope', 'role-group-parent', 'role-group-state', 'role-group-caption',
    'role-labels', 'role-options', 'role-option-label', 'role-initial', 'role-pinned', 'role-focus',
))
REASONS = frozenset('word-copy-' + phase for phase in (
    'original', 'library', 'review', 'review-unconfirmed', 'save', 'packet', 'reader', 'panel', 'result', 'restart',
)) | PRE_PACKET_REASONS | LIBRARY_REASONS
ID = re.compile(cv.ID)
DIGEST = re.compile(r'[0-9a-f]{64}')
VISIBLE = {'VISIBLE'}
READY = cv.AVAILABLE - {'SHOWING'}
TEXT = cv.VALUES | {'list item', 'status', 'status bar'}
COPY = 'Save a Word copy…'
DETAILS = 'File and review details'
LIBRARY_LOADING = 'Loading saved documents and reviews…'
REVIEW_PREPARING = 'Preparing the review…'
REVIEW_UNCONFIRMED = 'The review is not confirmed. Refresh saved reviews before continuing.'
ROLE_GROUPS = {'grouping', 'panel', 'section'}
RADIO = 'radio button'
DOCUMENT_ROLES = ('CV', 'Cover letter', 'Other document')
DISCLOSURES = {*cv.BUTTON_ROLES, 'toggle button', 'disclosure triangle'}
SAVE = 'Choose folder and save'
CHECK = 'Check saved copy'
CONFIRMED = 'Original saved CV confirmed. Compare saved text checks the Word paragraphs against your original review.'
PRIVACY = ('This copies personal files outside Kareero to the chosen folder. '
           'Other people may be able to read that folder, or it may be copied to a cloud service. '
           'No application is sent. Check saved copy compares the files without changing them.')
RESULT = {
    'cancel': 'Folder choice cancelled. No files were changed.',
    'save': 'Word copy saved in the chosen folder.',
    'check': 'The expected files match. This does not tell you when or how the copy was created.',
}
REFUSED = (
    'The original Word files or the chosen folder could not be verified.',
    'The original Word files could not be verified.',
    'Folder choice ended. Choose again when you are ready.',
    'A copy already exists at that location. Check the saved copy or choose another folder.',
    'The expected saved copy is missing in the chosen folder.',
    'The saved copy contains different files or contents.',
    'Kareero could not confirm whether the files were saved. Choose Check saved copy to verify the folder.',
    'Kareero could not confirm the saved copy. Choose Check saved copy to try the check again.',
)


class CopyFailure(WindowFailure):
    def __init__(self, phase):
        self.reason = 'word-copy-' + phase
        if self.reason not in REASONS:
            self.reason = 'word-copy-packet'
        Exception.__init__(self, self.reason)


def require(condition, phase):
    if not condition:
        raise CopyFailure(phase)


def unique(items, phase):
    items = list(items)
    require(len(items) == 1, phase)
    return items[0]


def has(tree, value, roles=TEXT):
    return any(row['role'] in roles and cv.values(row) == {value} and VISIBLE <= row['states'] for row in tree)


def leaf(tree, value, phase, scope=None, roles=TEXT):
    try:
        return cv.leaf_projection(tree, value, 'campaign-control', roles=roles, within=scope)
    except WindowFailure as error:
        if error.reason != 'campaign-control':
            raise
        raise CopyFailure(phase) from None


def section(tree, title, phase):
    heading = leaf(tree, title, phase, roles={'heading'})
    owner = cv.index_nodes(tree).get(heading['parent'])
    require(owner is not None, phase)
    return heading, cv.children(tree, owner)


def button(scope, label, phase):
    return unique(cv.named_buttons(scope, label), phase)


def wait(journey, projection, phase):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        tree, view = journey.snapshot()
        result = projection(tree)
        require(time.monotonic() < deadline, phase)
        if result is not None:
            return tree, view, result
        time.sleep(.10)
    raise CopyFailure(phase)


def activate(journey, label, selector, phase, *, before_input=None, guarded_return=None):
    def ready(tree):
        action = selector(tree)
        return action if action is not None and READY <= action['states'] else None

    _, _, initial = wait(journey, ready, phase)

    def pinned(tree):
        current = selector(tree)
        require(current is not None and current['id'] == initial['id'], phase)
        return [current]

    def witness(tree, control, view):
        if before_input:
            before_input()
        return True

    if guarded_return is None:
        return journey.activate(label, selector=pinned, verified=True, witness=witness)
    return journey.activate(label, selector=pinned, verified=True, witness=witness, guarded_return=guarded_return)


def activate_pre_packet(journey, stage, selector, *, reverse=False):
    """Pin one activation and keep the established 15s/40s traversal bounds."""
    deadline = time.monotonic() + 15
    unavailable = False
    while time.monotonic() < deadline:
        tree, _ = journey.snapshot()
        current = selector(tree)
        if current is not None:
            unavailable = True
            if READY <= current["states"] and time.monotonic() < deadline:
                binding = cv.control_binding(tree, current)
                break
        time.sleep(.10)
    else:
        raise CopyFailure(stage + ('-unavailable' if unavailable else '-unreached'))

    def pinned(tree):
        current = selector(tree)
        require(current is not None and cv.control_binding(tree, current) == binding, stage + '-lost')
        return current

    def focused(tree, current):
        focus = cv.focus_leaf(tree)
        return focus is not None and focus["id"] == current["id"]

    deadline = time.monotonic() + 40
    unavailable = False
    for _ in range(90):
        if time.monotonic() >= deadline:
            break
        tree, view = journey.snapshot()
        current = pinned(tree)
        owns_focus = focused(tree, current)
        if not READY <= current["states"]:
            unavailable = True
        elif owns_focus:
            if cv.AVAILABLE <= current["states"] and in_view(current, view):
                tree, view = journey.snapshot()
                current = pinned(tree)
                require(focused(tree, current) and cv.AVAILABLE <= current["states"] and in_view(current, view)
                        and time.monotonic() < deadline, stage + '-lost')
                journey.key('Return')
                return
            unavailable = True
        elif time.monotonic() < deadline:
            journey.key('shift+Tab' if reverse else 'Tab')
        else:
            break
        time.sleep(.06)
    raise CopyFailure(stage + ('-unavailable' if unavailable else '-unreached'))


def guarded_button(tree, heading, label, phase, *, optional=False):
    if not has(tree, heading, {'heading'}):
        return None
    _, scope = section(tree, heading, phase)
    if optional:
        matches = cv.named_buttons(scope, label)
        require(len(matches) <= 1, phase + '-lost')
        return matches[0] if matches else None
    return button(scope, label, phase)


def caption_words(row):
    return {' '.join(value.split()) for value in cv.values(row) if value.strip()}


def require_inverse_inventory(tree):
    require(bool(tree) and all(isinstance(row.get(key), tuple) for row in tree
                               for key in ('label_for_ids', 'description_for_ids')), 'library-checkbox')


def library_choice(tree, document):
    require_inverse_inventory(tree)
    heading, scope = section(tree, 'Saved documents', 'library-heading')
    filename = ' '.join(f'{document.filename} · DOCX'.split())
    version = f'Version {document.version}'
    caption = f'{filename} {version}'
    index = cv.index_nodes(tree)
    readable = [row for row in scope if row['role'] in cv.VALUES]
    require(any(caption_words(row) & {caption, version} for row in readable), 'library-file')

    checkboxes = [row for row in scope if row['native_role'] in cv.CHECKBOXES]
    choice = unique((row for row in checkboxes if VISIBLE <= row['states']
                     and ' '.join(row['name'].split()) == caption), 'library-checkbox')
    require(len(choice['label_ids']) == 1, 'library-checkbox')
    caption_id = choice['label_ids'][0]
    target = index.get(caption_id)
    row_id = choice['parent']
    require(target in readable and row_id != heading['parent'] and
            target['parent'] == target['actual_parent'] == row_id == choice['actual_parent'] and
            target['pid'] == choice['pid'], 'library-checkbox')

    parts = [row for row in cv.children(tree, target) if cv.values(row)]
    projection = [caption_words(row) for row in parts]
    target_words = caption_words(target)
    intact = target_words in (set(), {caption}) and projection == [{caption}]
    intact = intact or (target_words == {caption} and not parts)
    split = target_words in (set(), {caption}) and projection == [{filename}, {version}]
    require(intact or split, 'library-caption')
    target_ancestors = cv.ancestors(index, target)
    for row in (target, *parts):
        ancestors = cv.ancestors(index, row)
        local_path = [row, *(index[key] for key in ancestors[:ancestors.index(row_id)])]
        require(row['role'] in cv.VALUES and all(
            node['pid'] == target['pid'] and VISIBLE <= node['states'] and
            not {'EDITABLE', 'DEFUNCT'} & node['states'] and node['parent'] == node['actual_parent']
            for node in local_path
        ) and not any('EDITABLE' in index[key]['states'] for key in ancestors), 'library-caption')
    def reject_duplicate_caption(legend_parts=()):
        require(not any(
            row != target and row['id'] not in target_ancestors and row not in legend_parts
            and caption_id not in cv.ancestors(index, row) and caption_words(row) in ({caption}, {version})
            and VISIBLE <= row['states'] for row in readable
        ), 'library-caption')

    require(not any('CHECKED' in row['states'] for row in checkboxes if row != choice), 'library-selection')
    require(target['label_for_ids'] == (choice['id'],) and not any(
        row != target and choice['id'] in row['label_for_ids']
        or row != choice and row['native_role'] in cv.CHECKBOXES and caption_id in row['label_ids']
        for row in tree
    ), 'library-checkbox')

    def in_file(control):
        parent = control['parent']
        row = index[row_id]
        return (parent != heading['parent'] and control['actual_parent'] == parent and parent is not None
                and (row_id == parent or row['parent'] == row['actual_parent'] == parent)
                and index[parent]['pid'] == control['pid'] == choice['pid'])

    groups = [row for row in tree if row['native_role'] in ROLE_GROUPS and (
        ' '.join(row['name'].split()) == f'Use as {caption}' or caption_id in row['label_ids']
        or in_file(row) and row['name'].startswith('Use as')
        or caption_id in row['description_ids'] or row['id'] in target['description_for_ids']
    )]
    if 'CHECKED' not in choice['states']:
        require(not groups, 'library-role-group-unchecked-present')
        require(not target['description_for_ids'] and not any(caption_id in row['description_ids'] for row in tree),
                'library-role-labels')
        reject_duplicate_caption()
        return choice, None

    require(bool(groups), 'library-role-group-checked-missing')
    group = unique(groups, 'library-role-group-checked-duplicate')
    require(group in scope, 'library-role-group-scope')
    require(in_file(group), 'library-role-group-parent')
    require(VISIBLE <= group['states'] and not {'EDITABLE', 'DEFUNCT'} & group['states'],
            'library-role-group-state')
    require(' '.join(group['name'].split()) == f'Use as {caption}', 'library-role-group-caption')
    require(len(group['label_ids']) == 1, 'library-role-labels')
    legend_id = group['label_ids'][0]
    legend = index.get(legend_id)
    require(legend_id != caption_id and legend is not None
            and legend['parent'] == legend['actual_parent'] == group['id']
            and legend['label_for_ids'] == (group['id'],)
            and not any(group['id'] in row['label_for_ids'] or legend_id in row['label_ids']
                        for row in tree if row not in (legend, group)), 'library-role-labels')
    require(group['description_ids'] == (caption_id,) and target['description_for_ids'] == (group['id'],)
            and not any(group['id'] in row['description_for_ids'] for row in tree if row != target)
            and not any(caption_id in row['description_ids'] for row in tree if row != group),
            'library-role-labels')
    legend_parts = role_legend_parts(tree, legend, group['pid'], caption)
    reject_duplicate_caption(legend_parts)
    role_radios(tree, group)
    return choice, group


def role_legend_parts(tree, legend, owner, caption):
    full_name = f'Use as {caption}'

    def local(row):
        return (row['role'] in cv.VALUES and row['pid'] == owner and VISIBLE <= row['states']
                and not {'EDITABLE', 'DEFUNCT'} & row['states'])

    require(local(legend), 'library-role-labels')
    parts = [row for row in cv.children(tree, legend) if cv.values(row)]
    projection = [caption_words(row) for row in parts]
    words = caption_words(legend)
    if not parts:
        require(words == {full_name}, 'library-role-labels')
        return ()
    require(all(local(row) and row['parent'] == row['actual_parent'] == legend['id'] for row in parts),
            'library-role-labels')
    # A bridge may expose the legend's visible prefix and its accessible suffix
    # as two distinct local text objects. This never substitutes for the full
    # native fieldset name, which has already been checked independently.
    require((projection == [{full_name}] and words in (set(), {full_name}))
            or (projection == [{'Use as'}, {caption}] and words in (set(), {'Use as'}, {full_name}, {'Use as', full_name})),
            'library-role-labels')
    return parts


def visible_local_label(tree, label, pid, text):
    if (label['role'] not in cv.VALUES or label['pid'] != pid or not VISIBLE <= label['states']
            or {'EDITABLE', 'DEFUNCT'} & label['states']):
        return False
    descendants = [row for row in cv.children(tree, label) if cv.values(row)]
    if not descendants:
        return caption_words(label) == {text}
    if len(descendants) != 1 or caption_words(label) not in (set(), {text}):
        return False
    child = descendants[0]
    return (child['parent'] == child['actual_parent'] == label['id'] and child['role'] in cv.VALUES
            and child['pid'] == pid and VISIBLE <= child['states'] and not {'EDITABLE', 'DEFUNCT'} & child['states']
            and caption_words(child) == {text})


def role_radios(tree, group):
    index = cv.index_nodes(tree)
    members = cv.children(tree, group)
    radios = [row for row in members if row['native_role'] == RADIO]
    file_controls = cv.children(tree, index[group['parent']])
    require(tuple(radio['name'] for radio in radios) == DOCUMENT_ROLES
            and [row for row in file_controls if row['native_role'] == RADIO] == radios, 'library-role-options')
    labels = []
    for radio, name in zip(radios, DOCUMENT_ROLES):
        require(radio['pid'] == group['pid'] and READY <= radio['states']
                and not {'EDITABLE', 'DEFUNCT'} & radio['states'], 'library-role-options')
        require(len(radio['label_ids']) == 1, 'library-role-option-label')
        label_id = radio['label_ids'][0]
        label = index.get(label_id)
        branch = index[radio['parent']]
        require(radio['actual_parent'] == branch['id']
                and (branch == group or branch['parent'] == branch['actual_parent'] == group['id'])
                and branch['pid'] == group['pid'] and VISIBLE <= branch['states']
                and not {'EDITABLE', 'DEFUNCT'} & branch['states'], 'library-role-options')
        require(label in members and label['parent'] == label['actual_parent'] == branch['id']
                and visible_local_label(tree, label, group['pid'], name)
                and label['label_for_ids'] == (radio['id'],), 'library-role-option-label')
        require(not any(
            row != label and radio['id'] in row['label_for_ids']
            or row != radio and label_id in row['label_ids']
            for row in tree
        ), 'library-role-option-label')
        labels.append(label)
    return radios, labels


def focus_library(journey, selector, phase):
    try:
        journey.focus(selector, 'campaign-control', verified=True)
    except WindowFailure as error:
        if error.reason != 'campaign-control':
            raise
        raise CopyFailure(phase) from None


def pick_document(journey, document):
    journey.word_choice_inverse_labels = True
    try:
        pick_document_with_inverse_labels(journey, document)
    finally:
        journey.word_choice_inverse_labels = False


def pick_document_with_inverse_labels(journey, document):
    def library_arrived(tree):
        require_inverse_inventory(tree)
        return section(tree, 'Saved documents', 'library-heading') if has(tree, 'Saved documents', {'heading'}) else None

    tree, _, (heading, _) = wait(journey, library_arrived, 'library-heading')
    library_context = cv.form_context(tree, heading, 'Saved documents')

    def loaded(tree):
        require_inverse_inventory(tree)
        heading, scope = section(tree, 'Saved documents', 'library-heading')
        require(cv.form_context(tree, heading, 'Saved documents') == library_context, 'library-heading')
        if has(tree, LIBRARY_LOADING):
            loading = leaf(tree, LIBRARY_LOADING, 'library-file')
            require(loading in scope and not any(
                row['native_role'] in (*cv.CHECKBOXES, *cv.SELECTS, RADIO) and VISIBLE <= row['states'] for row in scope
            ), 'library-file')
            caption = f'{document.filename} · DOCX Version {document.version}'
            require(not has(scope, caption), 'library-file')
            return None
        return library_choice(tree, document)

    bound = loaded(tree)
    if bound is None:
        tree, _, bound = wait(journey, loaded, 'library-file')
    initial, _ = bound
    require('CHECKED' not in initial['states'], 'library-selection')

    def choice_context(tree, choice):
        target = cv.index_nodes(tree)[choice['label_ids'][0]]
        return tuple(cv.form_context(tree, control, 'Saved documents') for control in (choice, target))

    def same_handles(current, expected):
        keys = ('id', 'pid', 'native_role', 'parent', 'actual_parent',
                'label_ids', 'label_for_ids', 'description_ids', 'description_for_ids')
        return all(current[key] == expected[key] for key in keys)

    initial_context = choice_context(tree, initial)

    def current_library_choice(tree):
        heading, _ = section(tree, 'Saved documents', 'library-heading')
        require(cv.form_context(tree, heading, 'Saved documents') == library_context, 'library-heading')
        return library_choice(tree, document)

    def unchecked(tree):
        current, role = current_library_choice(tree)
        require(same_handles(current, initial) and choice_context(tree, current) == initial_context and
                role is None and 'CHECKED' not in current['states'], 'library-selection')
        return [current]

    focus_library(journey, unchecked, 'library-checkbox')
    tree, view = journey.snapshot()
    current = unchecked(tree)[0]
    focus = cv.focus_leaf(tree)
    require(focus is not None and current['id'] == focus['id'] and
            cv.AVAILABLE <= current['states'] and in_view(current, view), 'library-selection')
    journey.key('space')

    def after_choice(tree):
        checkbox, role = current_library_choice(tree)
        # Space may rebuild the panel. Re-prove the focused file and its label
        # at their original positions before pinning the new native handles.
        require(choice_context(tree, checkbox) == initial_context, 'library-selection')
        if 'CHECKED' not in checkbox['states']:
            return None
        return checkbox, role

    tree, _, (checkbox, role) = wait(journey, after_choice, 'library-selection')
    focus = cv.focus_leaf(tree)
    require(focus is not None and focus['id'] == checkbox['id'], 'library-selection')
    require(role is not None, 'library-role-group-checked-missing')

    def role_controls(tree, group):
        radios, labels = role_radios(tree, group)
        index = cv.index_nodes(tree)
        legend = index[group['label_ids'][0]]
        caption = index[group['description_ids'][0]]
        suffix = role_legend_parts(tree, legend, group['pid'], ' '.join(group['name'].split()).removeprefix('Use as '))
        return radios, [group, legend, caption, *suffix, *radios, *labels]

    def form_positions(tree, controls):
        return tuple(cv.form_context(tree, control, 'Saved documents') for control in controls)

    initial_radios, controls = role_controls(tree, role)
    require(not any('CHECKED' in radio['states'] for radio in initial_radios), 'library-role-initial')
    role_context = form_positions(tree, controls)
    checkbox_context = cv.form_context(tree, checkbox, 'Saved documents')

    def pinned_cv(tree):
        current = after_choice(tree)
        require(current is not None and same_handles(current[0], checkbox) and current[1] is not None,
                'library-role-pinned')
        radios, current_controls = role_controls(tree, current[1])
        require(len(current_controls) == len(controls)
                and all(same_handles(node, original) for node, original in zip(current_controls, controls))
                and form_positions(tree, current_controls) == role_context, 'library-role-pinned')
        require(not any('CHECKED' in radio['states'] for radio in radios), 'library-role-initial')
        return [radios[0]]

    focus_library(journey, pinned_cv, 'library-role-focus')
    tree, view = journey.snapshot()
    current = pinned_cv(tree)[0]
    focus = cv.focus_leaf(tree)
    require(focus is not None and current['id'] == focus['id'] and cv.AVAILABLE <= current['states']
            and in_view(current, view), 'library-role-focus')
    journey.key('space')

    def selected(tree, check_focus=False):
        bound = after_choice(tree)
        require(bound is not None and bound[1] is not None, 'library-cv')
        radios, current_controls = role_controls(tree, bound[1])
        require(cv.form_context(tree, bound[0], 'Saved documents') == checkbox_context
                and form_positions(tree, current_controls) == role_context, 'library-cv')
        current = radios[0]
        if check_focus:
            focus = cv.focus_leaf(tree)
            require(focus is not None and focus['id'] == current['id'], 'library-cv')
        require(not any('CHECKED' in radio['states'] for radio in radios[1:]), 'library-cv')
        return current if 'CHECKED' in current['states'] else None

    _, view, current = wait(journey, lambda tree: selected(tree, True), 'library-cv')
    require(cv.AVAILABLE <= current['states'] and in_view(current, view), 'library-cv')

    def review(tree):
        require(selected(tree) is not None, 'library-cv')
        require(not has(tree, 'Review your packet', {'heading'}) and not has(tree, REVIEW_PREPARING)
                and not has(tree, REVIEW_UNCONFIRMED), 'review')
        return guarded_button(tree, 'Saved documents', 'Review selected documents', 'review-documents', optional=True)

    activate_pre_packet(journey, 'review-documents', review)


# Only the redundant aggregate supplied by a reviewed item can carry these
# separators. The item name and its paragraph still prove the literal caption.
REVIEW_CAPTION_EDGE = r'(?:\r\n|[ \t\n\r\u00a0\u202f\u2028\u2029])?'


def redundant_review_caption(members, item, item_rows, member, name):
    return (
        item['name'] == name and item['role'] == 'list item'
        and item.get('child_count') == members.get('child_count') == 1
        and item_rows == [item, member]
        and member['role'] == member['native_role'] == 'paragraph' and member.get('child_count') == 0
        and member['parent'] == member['actual_parent'] == item['id']
        and cv.values(member) == {name}
        and all('VISIBLE' in row['states'] and 'EDITABLE' not in row['states'] for row in (item, member))
        and re.fullmatch(REVIEW_CAPTION_EDGE + re.escape(name) + REVIEW_CAPTION_EDGE, item['text']) is not None
    )


@dataclass(frozen=True)
class Card:
    packet_id: str
    action: dict | None


def packet_card(tree, document, identity, saved, packet_id=None, *, optional_save=False):
    phase = 'packet' if saved else 'review'
    title = 'Saved packet' if saved else 'Review your packet'
    if not has(tree, title, {'heading'}):
        return None
    heading, scope = section(tree, title, phase)
    index = cv.index_nodes(tree)
    owner = index[heading['parent']]
    if not saved:
        require(owner['native_role'] in cv.REGION_ROLES and owner['name'] == title
                and owner.get('label_ids') == (heading['id'],)
                and heading['actual_parent'] == owner['id']
                and heading['native_role'] == 'heading' and heading['pid'] == owner['pid']
                and VISIBLE <= owner['states'], phase)
        require([row['id'] for row in tree if row['native_role'] in cv.REGION_ROLES
                 and row['name'] == title and VISIBLE <= row['states']] == [owner['id']], phase)
    pattern = re.compile(r'Packet version (' + cv.ID + ')')
    ids = {match[1] for row in scope if row['role'] in TEXT and VISIBLE <= row['states']
           for value in cv.values(row) if (match := pattern.fullmatch(value))}
    found = unique(ids, phase)
    require(packet_id is None or packet_id == found, phase)
    leaf(tree, 'Packet version ' + found, phase, scope)
    leaf(tree, 'Opportunity: ' + cv.ROLE, phase, scope)
    authority, tenant, posting = identity
    leaf(tree, f'Verified source: {authority} · {tenant} · Posting reference: {posting}', phase, scope)
    name = f'{document.filename} · CV · Version {document.version} · {document.digest}'
    if saved:
        member = leaf(tree, name, phase, scope)
        item = member if member['role'] == 'list item' else cv.nearest_item(tree, member)
        parent = index.get(item['parent'])
        require(parent is not None and parent in scope and parent['role'] == 'list' and
                [row['id'] for row in scope if row['role'] == 'list item' and row['parent'] == parent['id']] == [item['id']], phase)
    else:
        members = unique((row for row in scope if row['native_role'] == 'list'), phase)
        item = unique((row for row in scope if row['native_role'] == 'list item'), phase)
        require(members['parent'] == members['actual_parent'] == owner['id']
                and item['parent'] == item['actual_parent'] == members['id']
                and members['pid'] == item['pid'] == owner['pid']
                and all(VISIBLE <= row['states'] for row in (members, item)), phase)
        item_rows = [item, *cv.children(tree, item)]
        member = leaf(tree, name, phase, item_rows)
        exact = [row for row in scope if name in cv.values(row)]
        lineage = cv.ancestors(index, member)
        list_rows = cv.children(tree, members)
        item_ids = {row['id'] for row in item_rows}
        redundant_item = bool(cv.values(item) - {name}) and redundant_review_caption(
            members, item, item_rows, member, name,
        )
        require(all(row == member or row['id'] in lineage for row in exact)
                and not cv.values(members)
                and {row['id'] for row in list_rows} == item_ids
                and all(cv.values(row) <= {name} or (row is item and redundant_item) for row in item_rows)
                and all(row['pid'] == owner['pid'] and row['actual_parent'] == row['parent']
                        for row in item_rows), phase)
    label = cv.action_label('Read saved CV', document.version) if saved else 'Save this packet'
    if optional_save and not saved:
        matches = cv.named_buttons(scope, label)
        require(len(matches) <= 1, 'save-packet-lost')
        action = matches[0] if matches else None
    else:
        action = button(scope, label, phase)
    if saved:
        require(action in cv.children(tree, item), phase)
    elif action is not None:
        require(action['parent'] == action['actual_parent'] == owner['id']
                and action['pid'] == owner['pid'], phase)
    return Card(found, action)


def reviewed_packet_arrival(tree, document, identity, packet_id=None):
    preparing = has(tree, REVIEW_PREPARING)
    unconfirmed = has(tree, REVIEW_UNCONFIRMED)
    if preparing or unconfirmed:
        require(not (preparing and unconfirmed) and not has(tree, 'Review your packet', {'heading'})
                and not has(tree, 'Save this packet', set(cv.BUTTON_ROLES)), 'review')
        require(not unconfirmed, 'review-unconfirmed')
        return None
    return packet_card(tree, document, identity, False, packet_id, optional_save=True)


def save_packet(journey, file):
    document = file.document
    source = file.lineage['opportunity']['observation']
    identity = tuple(source[key] for key in ('authority', 'tenant', 'postingId'))

    def leave_draft(tree):
        version, length, _, _ = cv.saved_file_identity(tree)
        require((version, length) == (document.version, document.size), 'original')
        return guarded_button(tree, 'Campaign CV draft', 'Back to document preparation', 'draft-back', optional=True)

    activate_pre_packet(journey, 'draft-back', leave_draft, reverse=True)
    activate_pre_packet(journey, 'preparation-back', lambda tree:
        guarded_button(tree, 'Prepare a document', 'Back to packet', 'preparation-back', optional=True), reverse=True)
    pick_document(journey, document)
    _, _, reviewed = wait(journey, lambda tree: reviewed_packet_arrival(tree, document, identity), 'review')

    def save(tree):
        card = reviewed_packet_arrival(tree, document, identity, reviewed.packet_id)
        return card.action if card else None

    activate_pre_packet(journey, 'save-packet', save)

    def confirmed(tree):
        card = packet_card(tree, document, identity, True, reviewed.packet_id)
        return card if card is not None and READY <= card.action['states'] else None

    wait(journey, confirmed, 'save')
    return reviewed.packet_id


def confirmed_reader(tree, packet):
    document = packet.document
    if not has(tree, 'Original saved CV', {'heading'}):
        return None
    _, scope = section(tree, 'Original saved CV', 'reader')
    if not has(scope, CONFIRMED):
        require(not has(scope, 'Read saved CV again', set(cv.BUTTON_ROLES)), 'reader')
        return None
    leaf(tree, f'{document.filename} · Version {document.version}', 'reader', scope)
    return scope, leaf(tree, CONFIRMED, 'reader', scope)


def details_control(tree, scope):
    caption = leaf(tree, DETAILS, 'reader', scope, roles=TEXT | DISCLOSURES)
    index = cv.index_nodes(tree)
    lineage = {caption['id'], *cv.ancestors(index, caption)}
    control = unique((row for row in scope if row['id'] in lineage and row['native_role'] in DISCLOSURES
                      and cv.values(row) in (set(), {DETAILS}) and READY <= row['states']), 'reader')
    owner = index.get(control['parent'])
    require(owner is not None, 'reader')
    return control, cv.children(tree, owner)


def visible_details(scope):
    # These prefixes identify evidence rows only. A matching complete line is
    # required before the copy control can receive input.
    return {value for row in scope if VISIBLE <= row['states'] for value in cv.values(row)
            if value.startswith('Confirmed Word file ·')
            or value.startswith('Packet version ') and ' · Word SHA-256 ' in value}


def original_reader(tree, packet, binding=None):
    reader = confirmed_reader(tree, packet)
    if reader is None:
        return None
    scope, _ = reader
    summary, details = details_control(tree, scope)
    require(binding is None or cv.control_binding(tree, summary) == binding, 'reader')
    document = packet.document
    require(DIGEST.fullmatch(document.digest) and DIGEST.fullmatch(packet.review_digest)
            and DIGEST.fullmatch(packet.original_review_digest), 'reader')
    expected = {f'Packet version {packet.packet_id} · Word SHA-256 {document.digest}',
                f'Confirmed Word file · {document.size} bytes · Original review {document.operation} · '
                f'Review SHA-256 {packet.original_review_digest} · Packet review SHA-256 {packet.review_digest}'}
    observed = visible_details(scope)
    require(observed <= expected and observed == visible_details(details), 'reader')
    if observed != expected:
        return None
    for value in expected:
        leaf(tree, value, 'reader', details)
    return button(scope, COPY, 'reader')


READER_HEADING = 'Original saved CV'
READER_RETRY = 'Read saved CV again'
READER_RETRY_CUE = 'To retry, choose Read saved CV.'
READER_PENDING = 'Checking the original saved CV…'
READER_UNAVAILABLE = frozenset(
    reason + ' Choose Read saved CV again or Back to packet.' for reason in (
        'The original packet member could not be matched.',
        'The original saved packet could not be confirmed.',
        'This CV is not a supported original generated Word document.',
        'The original generated CV review could not be confirmed.',
        'The original saved Word file could not be confirmed.',
        'This saved Word document contains unsupported content.',
        'The workspace could not be checked.',
    )
)


def member_structure(tree, member_id):
    # Compare only the shape and native identities in the original slot.
    return tuple((row['id'], row['pid'], row['parent'], row['actual_parent'],
                  row['position'], row['native_role'], row['child_count'])
                 for row in tree if row['id'] == member_id or row['parent'] == member_id)


def terminal_reader_surface(tree, viewport, observation, original_opener, member_title):
    visible = {'VISIBLE', 'SHOWING'}

    def need(condition, detail):
        observation.need(condition, 'event-timeout-terminal-' + detail)

    def bound(row):
        return (row is not None and row['pid'] == observation.document_pid
                and row['parent'] == row['actual_parent']
                and not {'DEFUNCT', 'EDITABLE'} & row['states'])

    def shown(row):
        return visible <= row['states'] and in_view(row, viewport)

    def focused_leaf():
        try:
            return cv.focus_leaf(tree)
        except WindowFailure:
            need(False, 'focus')

    index = cv.index_nodes(tree)
    opener = index.get(observation.reader_button)
    need(bound(opener) and opener['parent'] == observation.reader_parent
         and opener['position'] == observation.reader_position
         and opener['native_role'] == observation.reader_role
         and opener['name'] == observation.reader_name, 'opener-identity')
    for node, role, parent, position in observation.reader_path:
        row = index.get(node)
        need(bound(row) and row['native_role'] == role
             and row['parent'] == parent and row['position'] == position, 'opener-identity')
    need(shown(opener), 'opener-visibility')
    need(READY <= opener['states'], 'opener-identity')
    try:
        original = original_opener(tree)
    except WindowFailure:
        need(False, 'member')
    need(original == opener, 'member')

    heading_rows = [row for row in tree if READER_HEADING in cv.values(row)
                    and row['native_role'] == 'heading']
    if not heading_rows:
        member = index.get(observation.reader_parent)
        remaining = READER_UNAVAILABLE | {READER_HEADING, member_title, READER_PENDING,
                                          READER_RETRY_CUE, READER_RETRY, CONFIRMED}
        need(not any(cv.values(row) & remaining for row in tree), 'heading')
        need(member is not None and not observation.prior_readers
             and member_structure(tree, member['id']) == observation.original_member, 'member')
        need(focused_leaf() == opener, 'focus')
        return 'opener-only'

    need(len(heading_rows) == 1, 'heading')
    heading = heading_rows[0]
    need(cv.values(heading) == {READER_HEADING} and heading['id'] not in observation.prior_readers
         and shown(heading), 'heading')
    owner = index.get(heading['parent'])
    need(bound(heading) and owner is not None and owner['native_role'] in ROLE_GROUPS
         and owner['parent'] == owner['actual_parent'] == opener['parent']
         and owner['pid'] == observation.document_pid
         and visible <= owner['states'] and 'DEFUNCT' not in owner['states']
         and cv.ancestors(index, heading).count(observation.document) == 1, 'reader-owner')

    scope = cv.children(tree, owner)
    try:
        member = leaf(tree, member_title, 'reader', scope)
    except WindowFailure:
        need(False, 'file-label')
    need(bound(member) and member['parent'] == owner['id'] and shown(member), 'file-label')
    statuses = READER_UNAVAILABLE | {READER_PENDING, READER_RETRY_CUE, CONFIRMED}
    feedback = [row for row in scope if row['native_role'] in TEXT and cv.values(row) & statuses]
    need(len(feedback) == 1, 'feedback-identity')
    status = feedback[0]
    values = cv.values(status)
    need(len(values) == 1 and bound(status) and status['parent'] == owner['id'], 'feedback-identity')
    need(shown(status), 'feedback-visibility')
    message = next(iter(values))
    retry = [row for row in scope if READER_RETRY in cv.values(row)]
    if message in READER_UNAVAILABLE:
        need(len(retry) == 1, 'feedback-identity')
        control = retry[0]
        need(control['native_role'] in cv.BUTTON_ROLES and cv.values(control) == {READER_RETRY}
             and bound(control) and READY <= control['states'], 'feedback-identity')
        need(shown(control), 'feedback-visibility')
    else:
        need(not retry, 'feedback-identity')
        if message == CONFIRMED:
            need(status['id'] not in observation.prior_confirmations, 'feedback-identity')

    focused = focused_leaf()
    need(focused in [opener, *scope] and bound(focused) and shown(focused), 'focus')
    if message in READER_UNAVAILABLE:
        return 'reader-unavailable'
    if message == READER_PENDING:
        return 'reader-pending'
    if message == READER_RETRY_CUE:
        return 'reader-retry'
    return 'reader-confirmed-focused' if focused == status else 'reader-confirmed-unfocused'


class ReaderConfirmation:
    """Wait for one owned focus transition without reading the whole native tree in its callback."""

    EVENT = 'object:state-changed:focused'
    TIMEOUT_DEPTH = {reason: depth for depth, stage in enumerate(cv.CONFIRMATION_TIMEOUT_STAGES)
                     for reason in stage}

    def __init__(self, journey, tree, chosen):
        self.journey = journey
        self.deadline = time.monotonic() + 15
        self.path = cv.campaign_document_path(tree)
        self.need(self.path is not None, 'document-initial-absent')
        self.need(self.path == journey.starting_document_path, 'document-initial-changed')
        self.document, self.document_pid, *_ = self.path[0]
        self.application, self.app_pid, *_ = self.path[-1]
        self.window = journey.app.window
        self.owner = journey.app.process.pid
        self.reader_button = chosen['id']
        self.reader_name = chosen['name']
        self.reader_parent = chosen['parent']
        self.reader_position = chosen['position']
        self.reader_role = chosen['native_role']
        self.prior_readers = {row['id'] for row in tree if READER_HEADING in cv.values(row)}
        self.need(chosen['native_role'] in cv.BUTTON_ROLES and bool(self.reader_name), 'evidence')
        index = cv.index_nodes(tree)
        self.reader_path = []
        current = chosen
        while current['id'] != self.document:
            parent = index.get(current['parent'])
            self.need(len(self.reader_path) < 55 and parent is not None
                      and current['actual_parent'] == parent['id']
                      and current['pid'] == self.document_pid, 'evidence')
            self.reader_path.append((current['id'], current['native_role'], parent['id'], current['position']))
            current = parent
        self.original_member = member_structure(tree, self.reader_parent)
        self.prior_confirmations = {row['id'] for row in tree if CONFIRMED in cv.values(row)}
        self.prior_confirmations.add(chosen['id'])
        self.queue = deque()
        self.armed = False
        self.failed = False
        self.timeout_stage = "dispatch"

    @staticmethod
    def need(condition, detail):
        if not condition:
            raise cv.WordConfirmationFailure(detail)

    def observed(self, stage):
        # Stage ties keep the first observation, even if a later gain has a
        # different unmet state or text predicate.
        if self.TIMEOUT_DEPTH[stage] > self.TIMEOUT_DEPTH[self.timeout_stage]:
            self.timeout_stage = stage

    def budget(self, detail='read-timeout'):
        if not time.monotonic() < self.deadline:
            if detail == 'event-timeout':
                if self.queue:
                    self.observed('queued')
                detail += '-' + self.timeout_stage
            self.need(False, detail)

    def current(self, boundary):
        edge = 'after' if boundary == 'event' else 'before'
        self.journey.app.active()
        self.need(self.journey.app.window == self.window and self.journey.app.process.pid == self.owner,
                  f'document-{edge}-owner')
        for node, pid, role, forward, parent, position in reversed(self.path):
            node.clear_cache()
            self.need(node.get_process_id() == pid and cv.belongs(pid, self.owner), f'document-{edge}-owner')
            self.need(node.getRoleName() == role, f'document-{edge}-role')
            if role in cv.DOCUMENT_ROLES | {'frame', 'window'}:
                state = node.getState()
                surface = 'document' if role in cv.DOCUMENT_ROLES else 'frame'
                reason = f'visibility-{boundary}-{surface}'
                self.need(state is not None, f'{reason}-absent')
                self.need(not state.contains(self.at.STATE_DEFUNCT), f'{reason}-defunct')
                self.need(state.contains(self.at.STATE_VISIBLE), f'{reason}-not-visible')
                # The web document owns the path. Only the window and actionable
                # controls must also be on screen for this confirmation.
                if surface == 'frame':
                    self.need(state.contains(self.at.STATE_SHOWING), f'{reason}-not-showing')
            if forward is not None:
                count = forward.childCount
                self.need(type(count) is int and 0 <= position < count <= cv.MAX_NODES
                          and node.get_parent() == parent and node.get_index_in_parent() == position
                          and forward.getChildAtIndex(position) == node, f'document-{edge}-parent')
        self.need(self.application.get_process_id() == self.app_pid, f'document-{edge}-owner')
        self.need(self.event_application.getRoleName() == 'application'
                  and self.event_application.get_process_id() == self.event_app_pid
                  and cv.belongs(self.event_app_pid, self.owner), f'document-{edge}-owner')
        self.need(self.document.getApplication() == self.event_application, f'document-{edge}-application')

    def arm_at_dispatch(self):
        self.budget()
        try:
            self.current('dispatch')
            # Prove the existing slots still lead to this exact focused button.
            # Do not walk siblings, project a new tree, or choose another control.
            for node, role, parent, position in reversed(self.reader_path):
                node.clear_cache()
                count = parent.childCount
                self.need(type(count) is int and 0 <= position < count <= cv.MAX_NODES
                          and parent.getChildAtIndex(position) == node
                          and node.get_parent() == parent and node.get_index_in_parent() == position
                          and node.get_process_id() == self.document_pid
                          and node.getApplication() == self.event_application
                          and node.getRoleName() == role, 'evidence')
            button = self.reader_button
            state = button.getState()
            self.need(button.name == self.reader_name and state is not None
                      and not state.contains(self.at.STATE_DEFUNCT)
                      and not state.contains(self.at.STATE_EDITABLE)
                      and all(state.contains(getattr(self.at, 'STATE_' + flag))
                              for flag in cv.AVAILABLE | {'FOCUSED'}), 'evidence')
        except WindowFailure:
            raise
        except Exception:
            raise cv.WordConfirmationFailure('evidence') from None
        self.budget()
        self.armed = True

    def receive(self, event, _):
        if not self.armed:
            return
        try:
            raw = getattr(event, 'rawType', None)
            kind = ':'.join(str(event.type if raw is None else raw).split(':')[:3])
            if kind != self.EVENT or event.detail1 != 1:
                return
            if len(self.queue) >= cv.MAX_ARRIVAL_EVENTS:
                self.failed = True
                return
            self.queue.append(event.source)
        except Exception:
            self.failed = True

    def dispatch(self, detail):
        for _ in range(cv.MAX_ARRIVAL_EVENTS):
            self.budget(detail)
            if not self.context.pending():
                return
            self.context.iteration(False)
        self.need(not self.context.pending(), detail if not self.armed else 'evidence')

    def target(self, node):
        if node is None:
            self.observed('missing-source')
            return None
        if node in self.prior_confirmations:
            self.observed('prior-confirmation')
            return None
        self.need(cv.belongs(node.get_process_id(), self.owner)
                  and node.getApplication() == self.event_application, 'owner')
        node.clear_cache()
        state = node.getState()
        if state is None:
            self.observed('state-unavailable')
            return None
        if state.contains(self.at.STATE_DEFUNCT):
            self.observed('defunct')
            return None
        for flag, stage in (('FOCUSED', 'unfocused'), ('VISIBLE', 'invisible'), ('SHOWING', 'not-showing')):
            if not state.contains(getattr(self.at, 'STATE_' + flag)):
                self.observed(stage)
                return None
        name = node.name or ''
        if not name:
            try:
                text = node.queryText()
            except NotImplementedError:
                self.observed('text-unavailable')
                return None
            count = text.characterCount
            self.need(type(count) is int and 0 <= count <= MAX_TEXT, 'evidence')
            name = text.getText(0, count) if count else ''
        if name != CONFIRMED:
            self.observed('wording' if name else 'text-unavailable')
            return None
        self.current('event')
        self.observed('ancestry')
        seen = set()
        for _ in range(56):
            self.budget('event-timeout')
            if node == self.document:
                return True
            self.need(node is not None, 'document-ancestry-detached')
            self.need(node not in seen, 'document-ancestry-cycle')
            self.need(node.get_process_id() == self.document_pid
                      and node.getApplication() == self.event_application, 'owner')
            self.need(node.getRoleName() not in cv.DOCUMENT_ROLES, 'document-ancestry-nested')
            seen.add(node)
            node = node.get_parent()
        self.need(False, 'document-ancestry-depth')

    def wait(self):
        processed = 0
        while True:
            self.dispatch('event-timeout')
            self.observed('queued' if self.queue else 'no-gain')
            self.need(not self.failed, 'evidence')
            matched = None
            while self.queue:
                self.budget('event-timeout')
                source = self.queue.popleft()
                processed += 1
                self.need(processed <= cv.MAX_ARRIVAL_EVENTS, 'evidence')
                if self.target(source):
                    self.need(matched is None or matched == source, 'evidence')
                    matched = source
            if matched is not None:
                return matched
            time.sleep(min(.04, max(0, self.deadline - time.monotonic())))

    def quiet(self):
        try:
            return not self.failed and not self.queue and not self.context.pending()
        except Exception:
            return False

    def terminal_surface(self, original_opener, member_title):
        try:
            self.current('event')
        except WindowFailure as error:
            if isinstance(error, cv.WordConfirmationFailure) or error.reason == 'window-identity':
                return 'terminal-owner'
            return 'terminal-session'
        except Exception:
            return 'terminal-session'
        try:
            tree, viewport = self.journey.snapshot()
        except WindowFailure as error:
            if error.reason == 'window-identity' or (
                    isinstance(error, cv.FirstCopyTreeFailure) and error.reason.endswith(('-ancestry', '-document'))):
                return 'terminal-owner'
            return 'terminal-snapshot'
        except Exception:
            return 'terminal-snapshot'
        try:
            if (cv.campaign_document_path(tree) != self.path
                    or self.journey.app.window != self.window or self.journey.app.process.pid != self.owner):
                return 'terminal-owner'
            return terminal_reader_surface(tree, viewport, self, original_opener, member_title)
        except cv.WordConfirmationFailure as failure:
            return failure.reason.removeprefix('word-copy-confirm-event-timeout-')
        except Exception:
            return 'terminal-snapshot'

    def after_return(self, original_opener, member_title):
        registered = False
        retired = True
        first = None
        try:
            try:
                atspi, self.context, self.at, _ = cv.native_arrival_api()
                # WebKit's event application can be the qualified worker. The
                # main process, native frame and original document stay pinned.
                self.event_application = self.document.getApplication()
                self.need(self.event_application is not None, 'setup')
                self.event_app_pid = self.event_application.get_process_id()
                self.current('setup')
                listener = atspi.EventListener.new(self.receive, None)
                self.need(listener is not None, 'setup')
                registered = bool(listener.register_with_app(self.EVENT, None, self.event_application))
                self.need(registered, 'setup')
                self.dispatch('setup')  # Empty the event loop while receipt is disarmed.
                self.budget('setup')
            except WindowFailure:
                raise
            except Exception:
                raise cv.WordConfirmationFailure('setup') from None
            self.journey.key('Return', before_dispatch=self.arm_at_dispatch)
            try:
                source = self.wait()
            except WindowFailure:
                raise
            except Exception:
                raise cv.WordConfirmationFailure('evidence') from None
        except BaseException as error:
            first = error
            raise
        finally:
            self.armed = False
            diagnostic = (registered and isinstance(first, cv.WordConfirmationFailure)
                          and first.reason == 'word-copy-confirm-event-timeout-no-gain')
            quiet_before = self.quiet() if diagnostic else False
            self.queue.clear()
            if registered:
                try:
                    retired = bool(listener.deregister(self.EVENT))
                except Exception:
                    retired = False
            if first is None:
                self.need(retired, 'teardown')
                self.budget()
            elif diagnostic:
                if not quiet_before:
                    surface = 'terminal-loop-before'
                elif not retired:
                    surface = 'terminal-removal'
                elif not self.quiet():
                    surface = 'terminal-loop-after'
                else:
                    surface = self.terminal_surface(original_opener, member_title)
                raise cv.WordConfirmationFailure('event-timeout-' + surface) from None
        return source


@contextmanager
def observe_confirmation(journey, stage):
    previous = journey.word_confirmation_stage
    journey.word_confirmation_stage = stage
    try:
        yield
    finally:
        journey.word_confirmation_stage = previous


def expand_reader_details(journey, packet, receipt=None):
    if receipt is None:
        tree, _, (scope, status) = wait(journey, lambda tree: confirmed_reader(tree, packet), 'reader')
    else:
        observation, source = receipt
        observation.budget()
        with observe_confirmation(journey, 'read'):
            tree, view = journey.snapshot()
        observation.budget()
        observation.need(cv.campaign_document_path(tree) == observation.path, 'document-final-changed')
        try:
            confirmed = confirmed_reader(tree, packet)
        except CopyFailure:
            raise cv.WordConfirmationFailure('evidence') from None
        observation.need(confirmed is not None, 'evidence')
        scope, status = confirmed
    focused = cv.focus_leaf(tree)
    index = cv.index_nodes(tree)
    focus = focused in scope and cv.values(focused) == {CONFIRMED} and (
        focused == status or focused['id'] in cv.ancestors(index, status))
    if receipt is None:
        require(focus, 'reader')
    else:
        observation.need(focus and focused['id'] == source and in_view(focused, view) and
                         {'VISIBLE', 'SHOWING'} <= status['states'], 'evidence')
    summary, _ = details_control(tree, scope)
    binding = cv.control_binding(tree, summary)

    def closed_summary(tree):
        reader = confirmed_reader(tree, packet)
        require(reader is not None, 'reader')
        scope, _ = reader
        current, _ = details_control(tree, scope)
        require(cv.control_binding(tree, current) == binding and not visible_details(scope), 'reader')
        return [current]

    closed_summary(tree)
    if receipt is None:
        journey.activate(DETAILS, selector=closed_summary, reverse=True, verified=True)
    else:
        first_navigation = True

        def from_confirmation(tree):
            nonlocal first_navigation
            actions = closed_summary(tree)
            if first_navigation:
                current = cv.focus_leaf(tree)
                observation.need(current is not None and current['id'] == source
                                 and cv.values(current) == {CONFIRMED}, 'evidence')
                first_navigation = False
            return actions

        with observe_confirmation(journey, 'navigation'):
            journey.activate(DETAILS, selector=from_confirmation, reverse=True, verified=True,
                             input_budget=observation.budget)
    return binding


def copy_panel(tree, packet):
    if not has(tree, 'Save a Word copy', {'heading'}):
        return None
    _, scope = section(tree, 'Save a Word copy', 'panel')
    document = packet.document
    for value in (cv.ROLE, f'Packet version {packet.packet_id}', f'{document.filename} · Version {document.version}',
                  f'Subfolder: Kareero application {packet.packet_id}', 'CV variant.docx', PRIVACY):
        leaf(tree, value, 'panel', scope)
    require(not any(row['native_role'] in cv.CHECKBOXES and VISIBLE <= row['states'] for row in scope), 'panel')
    require(not any(has(scope, message) for message in REFUSED), 'result')
    return scope


@contextmanager
def observe_first_copy_tree(journey, stage):
    previous = journey.first_copy_tree_stage
    journey.first_copy_tree_stage = stage
    try:
        yield
    finally:
        journey.first_copy_tree_stage = previous


def open_copy_panel(journey, packet, identity=('greenhouse', 'synthetic', '42'), *, first_cancel=False):
    def reader_entry(tree):
        card = packet_card(tree, packet.document, identity, True, packet.packet_id)
        return card.action if card else None

    def read_at_the_final_edge(tree, _view, chosen):
        observation = ReaderConfirmation(journey, tree, chosen)
        member_title = f'{packet.document.filename} · Version {packet.document.version}'
        return observation, observation.after_return(reader_entry, member_title)

    label = cv.action_label('Read saved CV', packet.document.version)
    if first_cancel:
        with observe_first_copy_tree(journey, 'reader'):
            receipt = activate(journey, label, reader_entry, 'reader', guarded_return=read_at_the_final_edge)
        with observe_first_copy_tree(journey, 'details'):
            binding = expand_reader_details(journey, packet, receipt)
    else:
        activate(journey, label, reader_entry, 'reader')
        binding = expand_reader_details(journey, packet)
    with observe_first_copy_tree(journey, 'panel') if first_cancel else nullcontext():
        activate(journey, COPY, lambda tree: original_reader(tree, packet, binding), 'reader')


def use_chooser(journey, packet, folder, action):
    label = CHECK if action == 'check' else SAVE

    def opener(tree):
        scope = copy_panel(tree, packet)
        return button(scope, label, 'panel') if scope is not None else None

    with observe_first_copy_tree(journey, 'cancel-opener') if action == 'cancel' else nullcontext():
        _, _, before = wait(journey, lambda tree: node if (node := opener(tree)) is not None and
                            READY <= node['states'] else None, 'panel')
        activate(journey, label, opener, 'panel', before_input=lambda: gtk.pin_main(journey.app))
    gtk.choose_folder(journey.app, action, packet.packet_id, packet.document.filename, folder)

    def result(tree):
        scope = copy_panel(tree, packet)
        require(scope is not None, 'result')
        control = button(scope, label, 'result')
        focus = cv.focus_leaf(tree)
        require(focus is not None and focus['id'] == control['id'] == before['id'], 'result')
        if has(scope, RESULT[action]) and READY <= control['states']:
            return leaf(tree, RESULT[action], 'result', scope)
        require(not any(has(scope, other) for key, other in RESULT.items() if key != action), 'result')
        return None

    with observe_first_copy_tree(journey, 'cancel-result') if action == 'cancel' else nullcontext():
        wait(journey, result, 'result')


def copy_from_packet(journey, packet, folder, cancel_verified):
    open_copy_panel(journey, packet, first_cancel=True)
    use_chooser(journey, packet, folder, 'cancel')
    cancel_verified()
    use_chooser(journey, packet, folder, 'save')


def check_after_restart(journey, scope, packet, folder):
    context, source = scope['context'], scope['publication']
    require((packet.goal_id, packet.campaign_id, packet.assessment_id, packet.vacancy_id, packet.verification_id)
            == (context['selection']['goalId'], context['campaignId'], context['assessmentId'],
                context['selection']['vacancyId'], source['verificationId']), 'restart')
    identity = tuple(source['identity'][key] for key in ('authority', 'tenant', 'postingId'))
    require(source['title'] == cv.ROLE and ID.fullmatch(packet.packet_id) and DIGEST.fullmatch(packet.review_digest), 'restart')
    cv.open_goal(journey)
    journey.retain_document()
    journey.activate('Open agent session', 'campaign-history')
    journey.activate('Review campaign documents', 'campaign-history')
    title = 'Campaign document packet'
    label = f'{cv.ROLE} · Publication {" / ".join(identity)}'
    activate(journey, label, lambda tree: guarded_button(tree, title, label, 'restart'), 'restart')

    document = packet.document
    label_stems = ('Open review · Saved', 'View saved packet · Earlier saved packet, review again before use')
    states = ('', ' · Local preparation only')
    labels = {f'{stem}{state} · Packet version {packet.packet_id}' for stem in label_stems for state in states}

    def saved_row(tree):
        if not has(tree, 'Saved reviews and packets', {'heading'}):
            return None
        _, scope = section(tree, 'Saved reviews and packets', 'restart')
        choices = [row for row in scope if row['role'] in cv.BUTTON_ROLES and row['name'] in labels and VISIBLE <= row['states']]
        if not choices:
            return None
        action = unique(choices, 'restart')
        index = cv.index_nodes(tree)
        item = unique((index[key] for key in action['description_ids'] if key in index), 'restart')
        require(item in scope and item['role'] == 'list', 'restart')
        members = [row for row in cv.children(tree, item) if row['role'] == 'list item']
        require(len(members) == 1, 'restart')
        leaf(tree, f'CV · {document.filename} · Version {document.version}', 'restart',
             [members[0], *cv.children(tree, members[0])])
        return action

    activate(journey, 'Open the original saved packet', saved_row, 'restart')
    open_copy_panel(journey, packet, identity)
    use_chooser(journey, packet, folder, 'check')
