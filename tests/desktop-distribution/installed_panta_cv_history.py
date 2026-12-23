"""Check the exact saved Word file and its original text using visible controls."""

import re

import installed_sourced_cv_window as cv


FILENAME = 'CV variant.docx'
REVIEWED = 'Reviewed revision 3. File not yet saved.'
SAVE = 'Save this document ' + REVIEWED
MATCHES = 'Text matches · 5 paragraphs. Page layout and CV approval require separate checks.'
ID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}')
DIGEST = re.compile(r'[0-9a-f]{64}')
TERMS = cv.VALUES | {'description term', 'term'}


def action_label(action, version):
    return f'{action} · {FILENAME} · Version {version}'


def after_heading(tree, title, reason):
    heading = cv.exact_value(tree, title, reason, {'heading'})
    prefix = heading['address'][:-1]
    rows = []
    for row in tree[tree.index(heading) + 1:]:
        if row['address'][:len(prefix)] != prefix:
            break
        rows.append(row)
    return heading, rows


def matching_value(tree, expected, reason):
    if isinstance(expected, str):
        return cv.exact_value(tree, expected, reason), expected
    candidates = [(row, {value for value in cv.text_values(row) if expected.fullmatch(value)})
                  for row in tree if row['role'] in cv.VALUES and 'VISIBLE' in row['states']
                  and 'EDITABLE' not in row['states'] and not any('EDITABLE' in parent['states']
                      and cv.descendant(parent, row) for parent in tree)]
    candidates = [(row, values) for row, values in candidates if values]
    candidates = [(row, values) for row, values in candidates
                  if not any(cv.descendant(parent, row) for parent, _ in candidates)]
    row, values = cv.unique(candidates, reason)
    return row, cv.unique(list(values), reason)


def reviewed_file(tree):
    reason = 'panta-cv-file-review'
    _, rows = after_heading(tree, 'CV file', reason)
    note = cv.exact_value(rows, REVIEWED, reason)
    submit = cv.unique(cv.named_controls(rows, SAVE, cv.BUTTONS), reason)
    cv.require(rows.index(note) < rows.index(submit), reason)
    cv.require(not any(value.startswith('Saved file version ') for row in rows for value in cv.text_values(row)), reason)
    cv.require(not cv.named_controls(rows, 'Check this file save', cv.BUTTONS, enabled=False), reason)
    cv.require(len(cv.named_controls(tree, SAVE, cv.BUTTONS)) == 1, reason)
    return submit


def live_file(tree, seed):
    reason = 'panta-cv-file-save'
    heading, rows = after_heading(tree, 'CV file', reason)
    name = cv.exact_value(rows, FILENAME, reason)
    version_row, version_label = matching_value(rows, re.compile(r'Saved file version ' + ID.pattern), reason)
    version = version_label.removeprefix('Saved file version ')
    length_row, length_label = matching_value(rows, re.compile(r'Revision 3 · [1-9][0-9]{0,8} bytes'), reason)
    length = int(length_label.split(' · ')[1].removesuffix(' bytes'))
    cv.require(0 < length <= 32 * 1024 * 1024 and version != seed['letter']['file']['fileVersionId'], reason)
    cv.require(rows.index(name) < rows.index(version_row) < rows.index(length_row), reason)
    inspect = cv.unique(cv.named_controls(rows, action_label('Inspect exported CV', version), cv.BUTTONS), reason)
    cv.require(not cv.named_controls(rows, 'Review CV file', cv.BUTTONS) and not cv.named_controls(rows, SAVE, cv.BUTTONS), reason)
    cv.require(not cv.named_controls(rows, 'Check this file save', cv.BUTTONS, enabled=False), reason)
    cv.require(len(cv.named_controls(tree, action_label('Inspect exported CV', version), cv.BUTTONS)) == 1, reason)
    return (version, length), {'heading': [heading], 'name': [name], 'version': [version_row],
                               'length': [length_row], 'inspect': [inspect]}


def paired_details(tree, heading, pairs, reason):
    _, rows = after_heading(tree, heading, reason)
    labels = set(label for label, _ in pairs)
    terms = []
    for label in labels:
        terms.extend((rows.index(row), label, row) for row in cv.readonly(rows, label, TERMS))
    terms.sort(key=lambda item: item[0])
    cv.require([label for _, label, _ in terms] == [label for label, _ in pairs], reason)
    result = []
    for index, ((start, label, term), (expected_label, expected)) in enumerate(zip(terms, pairs)):
        cv.require(label == expected_label, reason)
        end = terms[index + 1][0] if index + 1 < len(terms) else len(rows)
        value_node, value = matching_value(rows[start + 1:end], expected, reason)
        result.append((label, value, [term, value_node]))
    return result


def inspected_file(tree, seed, version, byte_length, confirmed=None):
    reason = 'panta-cv-file-inspect'
    control = cv.unique(cv.named_controls(tree, action_label('Compare saved text', version), cv.BUTTONS), reason)
    back = cv.unique(cv.named_controls(tree, action_label('Back', version), cv.BUTTONS), reason)
    status = cv.exact_value(tree, f'File confirmed · {FILENAME} · Version {version}. This check verifies the file only.', reason)
    pairs = [
        ('Size', f'{byte_length} bytes'), ('SHA-256', confirmed.content_digest if confirmed else DIGEST),
        ('Save-time lineage', 'Saved from a reviewed CV draft'), ('Draft', seed['binding']['draftId']),
        ('Saved revision and export claim', confirmed.saved_operation if confirmed else ID),
        ('Parent revision', ID), ('Original review', seed['root']['operationId']),
        ('Original review digest', seed['root']['reviewDigest']), ('Exported review digest', DIGEST),
    ]
    details = paired_details(tree, 'Confirmed file details', pairs, reason)
    values = {label: value for label, value, _ in details}
    cv.require(len({values['Saved revision and export claim'], values['Parent revision'], seed['root']['operationId']}) == 3, reason)
    cv.require(values['Exported review digest'] != seed['root']['reviewDigest'], reason)
    return {'status': [status], 'compare': [control], 'back': [back],
            **{label: rows for label, _, rows in details}}


def comparison_details(tree, seed, version):
    reason = 'panta-cv-file-text'
    status = cv.exact_value(tree, MATCHES, reason)
    back = cv.unique(cv.named_controls(tree, action_label('Back to file check', version), cv.BUTTONS), reason)
    file_status = cv.exact_value(tree, f'File confirmed · {FILENAME} · Version {version}. This check verifies the file only.', reason)
    candidates = []
    for owner in tree:
        if owner['role'] != 'list' or 'VISIBLE' not in owner['states']:
            continue
        items = [row for row in cv.children(tree, owner) if row['role'] == 'list item' and 'VISIBLE' in row['states']]
        if items and cv.readonly(cv.children(tree, items[0]), 'Opportunity'):
            candidates.append(items)
    items = cv.unique(candidates, reason)
    expected = [(cv.publication(seed, 'chosen')['title'], 'Opportunity'),
                (cv.ORIGINAL, 'Profile fact 1'), (cv.ORIGINAL, 'Profile fact 1'),
                (cv.ORIGINAL, 'Profile fact 2'), (cv.REVISED, 'Profile fact 2')]
    cv.require(len(items) == len(expected), reason)
    groups = {'status': [status], 'back': [back], 'file-status': [file_status]}
    for index, (item, (words, source)) in enumerate(zip(items, expected), 1):
        rows = cv.children(tree, item)
        paragraphs = [row for row in rows if row['role'] == 'paragraph' and 'VISIBLE' in row['states']]
        paragraph = cv.unique(paragraphs, reason)
        cv.require(words in cv.text_values(paragraph), reason)
        attribution = cv.exact_value(rows, source, reason)
        cv.require(rows.index(paragraph) < rows.index(attribution), reason)
        groups[f'paragraph-{index}'] = [paragraph, attribution]
    a, b = seed['facts']
    pairs = [('Profile fact 1', b['id']), ('Fact revision', b['revision']),
             ('Profile fact 2', a['id']), ('Fact revision', a['revision'])]
    for index, (_, _, values) in enumerate(paired_details(tree, 'Text sources', pairs, reason)):
        groups[f'source-{index}'] = values
    return groups


def inspect_and_compare(window, seed, version, byte_length, prefix, mark, confirmed=None):
    reason = 'panta-cv-file-inspect'
    cv.activate(window, action_label('Inspect exported CV', version), reason)
    cv.read_groups(window, lambda tree: inspected_file(tree, seed, version, byte_length, confirmed), reason)
    mark(prefix + '-file-inspected')
    reason = 'panta-cv-file-text'
    cv.activate(window, action_label('Compare saved text', version), reason)
    cv.read_groups(window, lambda tree: comparison_details(tree, seed, version), reason)
    mark(prefix + '-saved-text-compared')
    reason = 'panta-cv-file-return'
    cv.activate(window, action_label('Back to file check', version), reason, reverse=True)
    cv.arrived_named(window, action_label('Compare saved text', version), cv.BUTTONS, reason)
    cv.activate(window, action_label('Back', version), reason, reverse=True)
    cv.arrived_named(window, action_label('Inspect exported CV', version), cv.BUTTONS, reason)
    cv.require(not cv.named_controls(window.snapshot(), action_label('Compare saved text', version), cv.BUTTONS), reason)
    mark(prefix + '-file-closed')


def history_controls(tree, seed, confirmed):
    observation = cv.publication(seed, 'chosen')
    label = (f"CV variant · {observation['title']} · File recorded · {FILENAME} · File version {confirmed.file_version}"
             f" · Source {cv.identity(observation)} · Review ID {confirmed.saved_operation}")
    return cv.named_controls(tree, label, cv.BUTTONS)


def history_review_details(tree, seed, confirmed):
    reason = 'panta-cv-history-review'
    observation = cv.publication(seed, 'chosen')
    title = cv.exact_value(tree, observation['title'], reason, {'heading'})
    return {
        'title': [title],
        'version': [cv.exact_value(tree, f'Saved document version: {confirmed.file_version} · {FILENAME}', reason)],
        'publication': [cv.exact_value(tree, f"{observation['title']} · {cv.identity(observation)}", reason)],
        'review': [cv.exact_value(tree, f'Review ID: {confirmed.saved_operation}', reason)],
        'digest': [cv.exact_value(tree, f'{FILENAME} · CV · {confirmed.content_digest}', reason)],
        'inspect': [cv.unique(cv.named_controls(tree, action_label('Inspect exported CV', confirmed.file_version), cv.BUTTONS), reason)],
    }


def open_review(window, seed, confirmed):
    reason = 'panta-cv-history-review'
    selector = lambda tree: history_controls(tree, seed, confirmed)
    window.wait(lambda tree: bool(selector(tree)), reason)
    cv.focus_choice(window, selector, reason)
    cv.require(cv.in_view(cv.focused(window.snapshot(), selector, reason), window.client()), reason)
    window.key('Return', reason)
    cv.read_groups(window, lambda tree: history_review_details(tree, seed, confirmed), reason)
