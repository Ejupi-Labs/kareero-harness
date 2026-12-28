"""Read the installed Plain and Graphical versions through Agent and History."""

import re

import installed_panta_cv_history as history
import installed_panta_cv_window as panta
import installed_sourced_cv_window as cv
from installed_desktop_window import DISCLOSURES, SELECTS
from installed_pair_cv_phases import WORD_FAILURES


LAYOUT = 'Compare CV layouts'
CHOICE = 'Equal · Automatic flow · Photo off'
GENERATED = 'Generated file details · DOCX'
PROOF = 'Review and file details'
REVIEW = 'Review graphical CV'
SAVE = 'Save this document'
PENDING = {REVIEW: 'Reviewing the exact two-column CV…', SAVE: 'Saving the reviewed file locally…'}
REVIEWED = 'Revision 3 reviewed. Save this document to create its own local file.'
SAVED = 'Two-column CV saved locally. Find this version in Document review history.'
COMPARE = 'Compare saved CV files'
TOGGLES = (*cv.BUTTONS, 'toggle button')
SIZE = re.compile(r'([1-9][0-9]{0,2}(?:,[0-9]{3})*|[1-9][0-9]{0,7}) bytes · Editable Word document\.')
VERSION = re.compile('Saved file version ' + history.ID.pattern)
FILE_SIZE = re.compile(re.escape(history.FILENAME) + r' · [0-9,]+ bytes')
PROOF_SIZE = re.compile(r'DOCX · [0-9,]+ bytes · SHA-256')
DIGEST_ROLES = cv.VALUES | {'code'}


def words(seed):
    return [cv.publication(seed, 'chosen')['title'], cv.ORIGINAL, cv.ORIGINAL, cv.ORIGINAL, cv.REVISED]


def projection(tree, node, text, reason, *, painted=False):
    # WebKit may repeat one paragraph down a single chain of text nodes.
    # Siblings are separate occurrences, even if they have the same words.
    cv.require(not any('EDITABLE' in parent['states'] and cv.descendant(parent, node) for parent in tree), reason)
    last = None
    drawn = None
    if painted:
        for parent in tree:
            if cv.descendant(parent, node) and parent['role'] in cv.VALUES:
                cv.require('VISIBLE' in parent['states'] and not cv.text_values(parent), reason)
    for row in [node, *cv.children(tree, node)]:
        cv.require('EDITABLE' not in row['states'], reason)
        if row is not node and not cv.text_values(row):
            continue
        cv.require('VISIBLE' in row['states'] and (row['role'] in cv.VALUES or row['role'] == node['role'])
                   and cv.text_values(row) == {text} and (last is None or cv.descendant(last, row)), reason)
        last = row
        if painted and row['rect'] and min(row['rect'][2:]) > 0:
            drawn = row
    cv.require(not painted or drawn is not None, reason)
    return drawn if painted else node


def value(tree, text, reason, roles=cv.VALUES):
    return projection(tree, cv.exact_value(tree, text, reason, roles), text, reason)


def matching(tree, pattern, reason, *, receipt=False):
    row, label = history.matching_value(tree, pattern, reason)
    fallback = receipt and (not row['rect'] or min(row['rect'][2:]) <= 0)
    return projection(tree, row, label, reason, painted=fallback), label


def press(window, label, reason, *, roles=cv.BUTTONS, reverse=False, verify=None, seed=None):
    def control(tree):
        return [cv.unique(cv.named_controls(tree, label, roles), reason)]

    cv.focus_choice(window, control, reason, reverse)
    tree = window.snapshot()
    node = cv.focused(tree, control, reason)
    cv.require(cv.in_view(node, window.client()), reason)
    if verify:
        verify(tree)
    if seed:
        cv.grant(seed, 1)
    window.key('Return', 'pair-cv-save-activation' if label == SAVE else reason)
    return node['address']


def disclosure(tree, label, reason='pair-cv-details'):
    cv.require(label in (GENERATED, PROOF, 'Reading order'), reason)
    return [cv.unique([row for row in tree if row['role'] in (*DISCLOSURES, 'unknown')
                       and cv.AVAILABLE <= row['states'] and {'FOCUSABLE', 'FOCUSED'} & row['states']
                       and (row['name'] or row['text'].removeprefix('\ufffc')) == label], reason)]


def expand(window, label, verify=None):
    reason = 'pair-cv-details'
    select = lambda tree: disclosure(tree, label)
    cv.focus_choice(window, select, reason)
    tree = window.snapshot()
    row = cv.focused(tree, select, reason)
    cv.require('EXPANDED' not in row['states'] and cv.in_view(row, window.client()), reason)
    if verify:
        verify(tree)
    window.key('Return', reason)


def appearance(tree, graphical, reason='pair-cv-layout', *, locked=False):
    for label, chosen in (('Plain', not graphical), ('Graphical', graphical)):
        row = cv.unique(cv.named_controls(tree, label, ('radio button',), enabled=False), reason)
        enabled = row['states'] & {'ENABLED', 'SENSITIVE'}
        cv.require((not enabled if locked else cv.AVAILABLE <= row['states'])
                   and ('CHECKED' in row['states']) == chosen, reason)
    if graphical:
        value(tree, 'Let sections flow in their saved order.', reason)


def preview(tree, seed, plain, phase='changed', *, locked=False):
    prefix = f'pair-cv-preview-{phase}-'
    appearance(tree, True, prefix + 'appearance', locked=locked)
    if not locked:
        cv.require(not any(cv.readonly(tree, text) for text in PENDING.values()), prefix + 'ready')
    for label, expected in (('Column widths', 'Equal'), ('Section placement', 'Automatic flow')):
        reason = prefix + 'selector'
        control = cv.unique(cv.named_controls(tree, label, SELECTS, enabled=False), reason)
        # WebKit need not advertise a selection. Always require the effective
        # summary below, and never let it override a contradictory selection.
        # Native radios are disabled. The selects only receive aria-disabled.
        cv.require((cv.AVAILABLE <= control['states'] or (locked and not control['states'] & {'ENABLED', 'SENSITIVE'}))
                   and control.get('selected') in (set(), {expected}), reason)

    groups = {}

    def evidence(key, text, roles=cv.VALUES):
        reason = prefix + key
        row = cv.exact_value(tree, text, reason, roles)
        groups[key] = [projection(tree, row, text, reason, painted=True)]
        return row

    title = evidence('heading', 'Graphical · Estimated layout', {'heading'})
    note = evidence('note', 'Estimated columns. Word can wrap text and move it between pages differently.')
    cv.require(tree.index(title) < tree.index(note), prefix + 'note')
    evidence('choice', CHOICE)
    evidence('photo', 'Photo off')
    evidence('plain', f'Existing Plain file: {history.FILENAME} · Version {plain}')
    evidence('ready', 'Layout ready for revision 3. The actual pages have not been inspected.')
    order, = disclosure(tree, 'Reading order', prefix + 'order')
    details, = disclosure(tree, GENERATED, prefix + 'generated')
    cv.require(tree.index(note) < tree.index(order), prefix + 'order')
    cv.require(tree.index(order) < tree.index(details), prefix + 'generated')

    opening, *body = words(seed)
    markers = ('Left column', 'Right column')
    expected = [opening, markers[0], *body[:2], markers[1], *body[2:]]
    rows = tree[tree.index(note) + 1:tree.index(order)]
    matches = [row for row in rows if row['role'] in cv.VALUES and cv.text_values(row)
               and not cv.descendant(note, row) and 'VISIBLE' in row['states']]
    # Text children can prove paint, but only the two named headings own
    # the column boundaries. A paragraph with the same words cannot do so.
    headings = [row for row in matches if row['role'] == 'heading']
    cv.require(tuple(row['name'] for row in headings) == markers, prefix + 'markers')
    lines = [row for row in matches if not any(cv.descendant(parent, row) for parent in matches)]
    positions = [i for i, row in enumerate(lines) if cv.text_values(row).intersection(markers)]
    cv.require(len(positions) == 2, prefix + 'markers')
    cv.require(len(lines) == len(expected), prefix + 'count')
    cv.require(positions == [1, 4] and lines[1] is headings[0] and lines[4] is headings[1], prefix + 'markers')
    for i, (row, text) in enumerate(zip(lines, expected)):
        reason = prefix + ('markers' if i in positions else 'words')
        groups[f'line-{i}'] = [projection(tree, row, text, reason, painted=True)]
    return groups


def wait_groups(window, details, reason, *, settled=False, pending=None):
    # Only the existing initial wait may observe an incomplete preview.
    # After it settles a changed preview must stop even during a file wait.
    last = 'pair-cv-preview-wait-empty' if reason == 'pair-cv-preview' else reason

    def ready(tree):
        nonlocal last
        if pending and pending(tree):
            return False
        try:
            details(tree)
            return True
        except cv.CheckFailure as failed:
            if settled or (str(failed) != reason and not str(failed).startswith('pair-cv-preview-wait-')):
                raise
            last = str(failed)
            return False

    try:
        return window.wait(ready, reason)
    except cv.CheckFailure as failed:
        if str(failed) == reason:
            raise cv.CheckFailure(last) from None
        raise


def read_groups(window, details, reason, initial=None, *, settled=False, pending=None):
    tree = wait_groups(window, initial or details, reason, settled=settled, pending=pending)
    required = tuple(details(tree))
    cv.require(required, reason)
    seen = set()

    def collect(rows, viewport):
        groups = details(rows)
        cv.require(tuple(groups) == required, reason)
        seen.update(key for key, nodes in groups.items() if nodes and all(cv.in_view(node, viewport) for node in nodes))

    def incomplete():
        for key in required:
            if key in seen:
                continue
            if key.startswith('line-'):
                key = 'markers' if key in ('line-1', 'line-4') else 'words'
            if key in ('heading', 'note', 'choice', 'photo', 'plain', 'ready', 'markers', 'words'):
                return 'pair-cv-preview-view-' + key
        return reason

    window.scan(collect, lambda: len(seen) == len(required), reason, incomplete_reason=incomplete)
    cv.require(len(seen) == len(required), incomplete())


def generated(tree):
    reason = 'pair-cv-details'
    summary, = disclosure(tree, GENERATED)
    size, label = matching(tree, SIZE, reason)
    amount = SIZE.fullmatch(label)[1]
    length = int(amount.replace(',', ''))
    cv.require(0 < length <= 32 * 1024 * 1024 and amount in (str(length), f'{length:,}'), reason)
    marker = value(tree, 'SHA-256', reason)
    digests = {text for row in tree if row['role'] in DIGEST_ROLES for text in cv.text_values(row)
               if history.DIGEST.fullmatch(text)}
    digest = cv.unique(list(digests), reason)
    code = value(tree, digest, reason, DIGEST_ROLES)
    cv.require(tree.index(summary) < tree.index(size) < tree.index(marker) < tree.index(code), reason)
    return (length, digest, amount), {'size': [size], 'marker': [marker], 'digest': [code]}


def file_pending(tree, action, seed, plain, identity):
    # This observation can only keep the original wait open. It cannot mark
    # completion, supply viewport evidence or authorize another gesture.
    notices = [text for text in PENDING.values() if cv.readonly(tree, text)]
    if not notices:
        return False
    reason = 'pair-cv-review-pending' if action == REVIEW else 'pair-cv-save-pending'
    cv.require(notices == [PENDING[action]] and not cv.readonly(tree, REVIEWED) and not cv.readonly(tree, SAVED), reason)
    value(tree, notices[0], reason)
    preview(tree, seed, plain, locked=True)
    cv.require(generated(tree)[0] == identity, reason)
    return True


def saved_size(rows, pattern, expected, reason):
    row, label = matching(rows, pattern, reason, receipt=True)
    cv.require(label == expected, reason)
    return row


def saved_file(rows, seed, plain, amount):
    status = value(rows, SAVED, 'pair-cv-save-status')
    name = saved_size(rows, FILE_SIZE, f'{history.FILENAME} · {amount} bytes', 'pair-cv-save-file')
    reason = 'pair-cv-save-version'
    row, label = matching(rows, VERSION, reason, receipt=True)
    version = label.removeprefix('Saved file version ')
    cv.require(version not in (plain, seed['letter']['file']['fileVersionId'])
               and rows.index(status) < rows.index(name) < rows.index(row), reason)
    return version, {'status': [status], 'name': [name], 'version': [row]}


def save_graphical(window, seed, plain, mark):
    reason = 'pair-cv-layout'
    press(window, LAYOUT, reason, seed=seed)
    cv.arrived(window, lambda tree: cv.readonly(tree, LAYOUT, {'heading'}), reason)
    cv.observe_exact(window, 'Plain · Single column', reason, {'heading'})
    cv.focus_named(window, 'Plain', ('radio button',), reason)
    appearance(window.snapshot(), False)
    window.key('Right', reason)
    cv.arrived_named(window, 'Graphical', ('radio button',), reason)
    appearance(window.snapshot(), True)
    mark('agent-layout-opened')
    press(window, 'Preview layout', reason, verify=lambda tree: appearance(tree, True), seed=seed)

    def settled(rows):
        return preview(rows, seed, plain)

    read_groups(window, settled, 'pair-cv-preview', lambda rows: preview(rows, seed, plain, 'wait'))
    expand(window, GENERATED, verify=settled)

    def opened(rows):
        settled(rows)
        return generated(rows)

    tree = wait_groups(window, opened, 'pair-cv-details')
    identity, _ = generated(tree)
    length, digest, amount = identity

    def checked(rows):
        groups = settled(rows)
        observed, details = generated(rows)
        cv.require(observed == identity, 'pair-cv-details')
        return {**details, **groups}

    read_groups(window, checked, 'pair-cv-details', settled=True)
    mark('agent-graphical-previewed')
    reason = 'pair-cv-layout-review'
    press(window, REVIEW, reason, reverse=True, verify=checked, seed=seed)

    def reviewed(rows):
        groups = checked(rows)
        groups['status'] = [value(rows, REVIEWED, reason)]
        groups['save'] = [cv.unique(cv.named_controls(rows, SAVE, cv.BUTTONS), reason)]
        return groups

    read_groups(window, reviewed, reason, pending=lambda rows: file_pending(rows, REVIEW, seed, plain, identity))
    mark('agent-graphical-reviewed')
    press(window, SAVE, 'pair-cv-save-control', verify=reviewed, seed=seed)

    def saved(rows):
        groups = checked(rows)
        version, proof = saved_file(rows, seed, plain, amount)
        return version, {**groups, **proof}

    version, _ = saved(wait_groups(window, saved, 'pair-cv-save-status',
                                  pending=lambda rows: file_pending(rows, SAVE, seed, plain, identity)))

    def confirmed(rows):
        observed, groups = saved(rows)
        cv.require(observed == version, 'pair-cv-save-version')
        return groups

    read_groups(window, confirmed, 'pair-cv-save-view', settled=True)
    mark('agent-graphical-saved')
    press(window, 'Back to CV', 'pair-cv-return', reverse=True, verify=confirmed)
    cv.arrived_named(window, LAYOUT, cv.BUTTONS, 'pair-cv-return')
    cv.verify_draft(window, seed, (1, 0), 3, True)
    cv.require(history.live_file(window.snapshot(), seed)[0][0] == plain, 'pair-cv-return')
    mark('agent-layout-closed')
    return version, length, digest, amount


def prepare(window, seed_receipt, mark):
    seed = seed_receipt
    cv.grant(seed, 386)
    panta.enter_agent(window, seed, mark)
    heading = lambda tree: cv.readonly(tree, 'Campaign CV draft', {'heading'})
    cv.read_draft(window, seed, (0, 1), 1, False, heading)
    cv.reveal_focused(window, heading, 'sourced-cv-draft')
    mark('agent-draft-opened')
    panta.save_order(window, seed, 0, (1, 0), 1, False, 'agent-first', mark)
    panta.save_wording(window, seed, mark)
    plain, length = panta.save_word_file(window, seed, mark)
    history.inspect_and_compare(window, seed, plain, length, 'agent', mark)
    cv.verify_draft(window, seed, (1, 0), 3, True)
    version, size, digest, amount = save_graphical(window, seed, plain, mark)
    panta.save_order(window, seed, 1, (0, 1), 3, True, 'agent-later', mark)
    current(window, plain)
    # Keep display spelling in this observer only, outside the cold file record.
    return (plain, length, version, size, digest), amount


def current(window, version):
    tree = window.snapshot()
    cv.require(len(cv.named_controls(tree, 'Review CV file', cv.BUTTONS)) == 1 and
               not cv.named_controls(tree, history.action_label('Inspect exported CV', version), cv.BUTTONS),
               'panta-cv-current-draft')


def check_confirmed(seed, saved):
    reason = 'pair-cv-identity'
    ids = (saved.saved_operation, saved.current_operation, saved.graphical_operation, saved.file_version,
           saved.graphical_version, seed['letter']['file']['fileVersionId'])
    cv.require(all(type(key) is str and history.ID.fullmatch(key) for key in ids) and len(set(ids)) == len(ids), reason)
    cv.require(all(type(key) is str and history.DIGEST.fullmatch(key) for key in
                   (saved.content_digest, saved.graphical_digest, saved.graphical_review_digest))
               and saved.content_digest != saved.graphical_digest, reason)
    cv.require(all(type(n) is int and 0 < n <= 32 * 1024 * 1024 for n in
                   (saved.byte_length, saved.graphical_bytes)), reason)


def receipt_name(seed, saved):
    return (f'Graphical CV · {words(seed)[0]} · Saved locally · {CHOICE} · '
            f'File version {saved.graphical_version} · Review ID {saved.graphical_operation}')


def receipt(tree, seed, saved, amount):
    reason = 'pair-cv-history'
    cv.require(amount in (str(saved.graphical_bytes), f'{saved.graphical_bytes:,}'), reason)
    title, rows = history.after_heading(tree, 'Graphical CV · ' + words(seed)[0], reason)
    entries = ['Saved locally', CHOICE, f'{history.FILENAME} · {amount} bytes',
               'File version ' + saved.graphical_version, 'Review ID ' + saved.graphical_operation,
               'Saved source ' + saved.saved_operation, f'DOCX · {amount} bytes · SHA-256']
    groups = {'receipt': [projection(tree, title, 'Graphical CV · ' + words(seed)[0], reason)]}
    for i, text in enumerate(entries):
        pattern = {2: FILE_SIZE, 6: PROOF_SIZE}.get(i)
        groups[f'receipt-{i}'] = [saved_size(rows, pattern, text, reason) if pattern else value(rows, text, reason)]
    groups['digest'] = [value(rows, saved.graphical_digest, reason, DIGEST_ROLES)]
    groups['opener'] = [cv.unique(cv.named_controls(rows, COMPARE, cv.BUTTONS), reason)]
    indices = [tree.index(row) for row, in groups.values()]
    cv.require(indices == sorted(indices), reason)
    return rows, groups


def refused_parent_text(value, outer, marked, index, text, ordinal):
    if value in ordinal:
        return 'text-ordinal'
    if not outer:
        return 'nested-pair' if value == '\ufffc\ufffc' else 'nested-text'
    if value == '\ufffc\ufffc':
        return 'item-marked-pair' if marked else 'item-pair'
    if value == f'{index}.':
        return 'item-number'
    if value in (f'{index}.{text}', f'{index}. {text}'):
        return 'item-number-words'
    return 'item-text'


def numbered_paragraph(item, content, index, text):
    prefix = 'pair-cv-words-word-'
    marker_reason = 'pair-cv-words-word-marker'
    cv.require(all(not row['states'].intersection({'FOCUSABLE', 'FOCUSED'})
                   for row in [item, *content]), 'pair-cv-words-word-owner')
    # WebKit can project the separate marker as one object before the
    # words. Only the direct paragraph supplies the reading position.
    if text and item['name'] == text and item['text'] == '\ufffc' + text and len(content) == 2:
        marker, paragraph = content
        if (marker['address'] == (*item['address'], 0) and marker['role'] == 'text'
                and marker['name'] == '' and marker['text'] == f'{index}.'
                and paragraph['address'] == (*item['address'], 1) and paragraph['role'] == 'paragraph'
                and paragraph['name'] == '' and paragraph['text'] == text):
            return paragraph

    markers = [row for row in content if row['role'] in ('list marker', 'list item marker')
               or any(re.fullmatch(r'[0-9]+\.', value) for value in cv.text_values(row))]
    if markers:
        marker = markers[0]
        cv.require(len(markers) == 1 and content[0] is marker and len(content) > 1
                   and marker['address'][:-1] == item['address'] and marker['address'] < content[1]['address']
                   and marker['role'] in ('text', 'static', 'list marker', 'list item marker')
                   and cv.text_values(marker) == {f'{index}.'} and not cv.children(content, marker), marker_reason)
        content = content[1:]

    # A child object in the parent's text is structural only. Every step
    # must own the next directly and the final text must stand on its own.
    cv.require(bool(content), prefix + 'missing')
    cv.require(content[0]['role'] == 'paragraph', prefix + 'first-role')
    ordinal = (f'{index}.\ufffc', f'{index}. \ufffc')
    ancestors = set()
    parent = item
    for child in content:
        owner = child['address'][:-1]
        cv.require(owner == parent['address'], prefix + ('extra' if owner in ancestors else 'ancestry'))
        cv.require(parent is item or child['role'] in ('text', 'static'), prefix + 'child-role')
        cv.require(parent['name'] in ('', text),
                   prefix + ('name-ordinal' if parent['name'] in ordinal else 'parent-name'))
        if parent['text'] not in ('', text, '\ufffc'):
            part = refused_parent_text(parent['text'], parent is item, bool(markers), index, text, ordinal)
            cv.require(False, prefix + part)
        ancestors.add(parent['address'])
        parent = child
    cv.require(cv.text_values(parent) == {text}, prefix + 'terminal')
    return parent


def ordered_list(tree, owner, expected, key):
    prefix = f'pair-cv-words-{key}-'
    rows = cv.children(tree, owner)
    items = [row for row in rows if row['role'] == 'list item']
    cv.require('VISIBLE' in owner['states'] and 'EDITABLE' not in owner['states']
               and len({row['address'] for row in rows}) == len(rows)
               and all('VISIBLE' in row['states'] and 'EDITABLE' not in row['states']
                       and row['role'] not in (*TOGGLES, 'entry', 'list') for row in rows), prefix + 'owner')
    cv.require(len(items) == len(expected), prefix + 'count')
    cv.require([item['address'] for item in items] == sorted(item['address'] for item in items)
               and not any(cv.descendant(a, b) for a in items for b in items), prefix + 'order')
    cv.require(all(row in items or any(cv.descendant(item, row) for item in items) or
                   (not cv.text_values(row) and any(cv.descendant(row, item) for item in items))
                   for row in rows), prefix + 'owner')
    result = []
    for index, (item, text) in enumerate(zip(items, expected), 1):
        content = cv.children(rows, item)
        if key == 'word':
            if text and item['text'] == '\ufffc' + text:
                cv.require(item['address'] == (*owner['address'], index - 1), prefix + 'order')
            paragraph = numbered_paragraph(item, content, index, text)
            start = rows.index(item) + 1
            cv.require(rows[start:start + len(content)] == content, prefix + 'order')
            result.append(paragraph)
            continue
        projections, markers = [], []
        for row in [item, *content]:
            values = cv.text_values(row)
            if not values:
                continue
            if values == {text} and (row is item or row['role'] in cv.VALUES):
                cv.require(not projections or cv.descendant(projections[-1], row), prefix + 'text')
                projections.append(row)
            else:
                marker = row['role'] in ('list marker', 'list item marker') or any(
                    re.fullmatch(r'[0-9]+\.', value) for value in values)
                cv.require(not markers and not projections and row['address'][:-1] == item['address']
                           and row['role'] in ('text', 'static', 'list marker', 'list item marker')
                           and values == {f'{index}.'} and not cv.children(rows, row),
                           prefix + ('marker' if marker else 'text'))
                markers.append(row)
        cv.require(bool(projections), prefix + 'text')
        result.append(projections[-1])
    return result


def comparison(tree, seed, saved, opener, layout, amount):
    reason = 'pair-cv-identity'
    rows, groups = receipt(tree, seed, saved, amount)
    cv.require(groups['opener'][0]['address'] == opener, reason)
    title = value(rows, COMPARE, 'pair-cv-words-heading', {'heading'})
    area = rows[rows.index(title) + 1:]
    status = value(area, 'The saved wording matches in both files.', 'pair-cv-words-status')
    shared = value(area, f'Shared source revision {saved.saved_operation} · 5 paragraphs', 'pair-cv-words-shared')
    heading = value(area, layout + (' · single column' if layout == 'Plain' else ' · two columns'),
                    'pair-cv-words-layout', {'heading'})
    photo = value(area, 'No photo in this file.', 'pair-cv-words-photo')
    lists = [row for row in area if row['role'] == 'list']
    cv.require(len(lists) == 2, 'pair-cv-words-lists')
    cv.require(not any(row['role'] == 'image' for row in area), 'pair-cv-words-photo')
    files, paragraphs = lists
    cv.require(area.index(status) < area.index(files) < area.index(shared) < area.index(heading)
               < area.index(photo) < area.index(paragraphs), 'pair-cv-words-order')
    cv.require(paragraphs['name'] == f'Text in the saved {layout} file', 'pair-cv-words-label')
    identities = [f'{name} · {history.FILENAME} · File version {version}' for name, version in
                  (('Plain', saved.file_version), ('Graphical', saved.graphical_version))]
    groups.update(status=[status], shared=[shared], layout=[heading], photo=[photo])
    for key, owner, expected in (('file', files, identities), ('word', paragraphs, words(seed))):
        for i, row in enumerate(ordered_list(area, owner, expected, key)):
            groups[f'{key}-{i}'] = [row]
    return groups


def read_comparison(window, details):
    # Keep the original wait and sweep. Only comparison predicates may be
    # unresolved during the wait. Receipt, owner and window errors are final.
    empty = 'pair-cv-words-wait-empty'
    last = empty

    def ready(tree):
        nonlocal last
        try:
            details(tree)
            return True
        except cv.CheckFailure as failure:
            if str(failure) not in WORD_FAILURES:
                raise
            last = str(failure).replace('words-', 'words-wait-', 1)
            return False

    try:
        initial = window.wait(ready, empty)
    except cv.CheckFailure as failure:
        if str(failure) == empty:
            raise cv.CheckFailure(last) from None
        raise
    required = set(details(initial))
    cv.require(required, 'pair-cv-words')
    seen = set()

    def collect(tree, viewport):
        groups = details(tree)
        cv.require(set(groups) == required, 'pair-cv-words')
        seen.update(key for key, rows in groups.items() if rows and all(cv.in_view(node, viewport) for node in rows))

    window.scan(collect, lambda: seen == required, 'pair-cv-words',
                incomplete_reason=lambda: 'pair-cv-words-viewport')
    cv.require(seen == required, 'pair-cv-words-viewport')


def closed(tree, seed, saved, opener, viewport, amount):
    reason = 'pair-cv-return'
    trigger, = receipt(tree, seed, saved, amount)[1]['opener']
    cv.require(trigger['address'] == opener and 'FOCUSED' in trigger['states'] and cv.in_view(trigger, viewport)
               and not cv.readonly(tree, COMPARE, {'heading'})
               and not cv.named_controls(tree, 'Close comparison', cv.BUTTONS, enabled=False), reason)


def reopen(window, seed_receipt, confirmed, mark, amount):
    seed = seed_receipt
    cv.grant(seed, 172)
    check_confirmed(seed, confirmed)
    panta.open_goal(window, seed)
    mark('history-goal-opened')
    reason = 'pair-cv-history'
    press(window, 'Document review history', reason)
    cv.observe_exact(window, 'Document review history', reason, {'heading'})
    mark('history-opened')
    name = receipt_name(seed, confirmed)
    window.wait(lambda tree: bool(cv.named_controls(tree, name, cv.BUTTONS)), reason)
    press(window, name, reason)
    cv.arrived(window, lambda tree: cv.readonly(tree, 'Graphical CV · ' + words(seed)[0], {'heading'}), reason)
    expand(window, PROOF)

    def details(tree):
        return receipt(tree, seed, confirmed, amount)[1]

    cv.read_groups(window, details, reason)
    mark('history-graphical-selected')
    opener = press(window, COMPARE, reason, verify=details)
    cv.arrived(window, lambda tree: cv.readonly(tree, COMPARE, {'heading'}), reason)
    plain = lambda tree: comparison(tree, seed, confirmed, opener, 'Plain', amount)
    graphical = lambda tree: comparison(tree, seed, confirmed, opener, 'Graphical', amount)
    read_comparison(window, plain)
    mark('history-plain-read')
    press(window, 'Graphical', 'pair-cv-words', roles=TOGGLES, verify=plain)
    read_comparison(window, graphical)
    mark('history-graphical-read')
    reason = 'pair-cv-return'
    press(window, 'Close comparison', reason, reverse=True, verify=graphical)
    cv.arrived_named(window, COMPARE, cv.BUTTONS, reason)
    closed(window.snapshot(), seed, confirmed, opener, window.client(), amount)
    mark('history-comparison-closed')
    press(window, 'Back to goal', reason, reverse=True)
    cv.observe_exact(window, seed['goalTitle'], reason, {'heading'})
    mark('history-goal-returned')
    panta.enter_current_direct(window, seed, mark)
    cv.read_draft(window, seed, (0, 1), 4, True)
    current(window, confirmed.file_version)
    mark('history-current-draft-verified')
