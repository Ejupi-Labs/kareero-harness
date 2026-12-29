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
COMPARE_ACTIVATION = 'panta-cv-compare-activation'
COMPARE_STATUS = 'panta-cv-compare-status'
COMPARE_LIST = 'panta-cv-compare-list'
COMPARE_PARAGRAPH = 'panta-cv-compare-paragraph'
COMPARE_ATTRIBUTION = 'panta-cv-compare-attribution'
COMPARE_SOURCES = 'panta-cv-compare-sources'
COMPARE_VISIBLE = 'panta-cv-compare-visible'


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


def paired_details(tree, heading, pairs, reason, *, strict=False):
    _, rows = after_heading(tree, heading, reason)
    if strict:
        end = next((index for index, row in enumerate(rows) if row['role'] == 'heading'), len(rows))
        rows = rows[:end]
        cv.require(len({row['address'] for row in rows}) == len(rows), reason)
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
    if strict:
        values = [(node, expected) for label, value, (term, definition) in result
                  for node, expected in ((term, label), (definition, value))]
        for node, expected in values:
            projections = [row for row in rows if row == node or cv.descendant(node, row)]
            textual = [row for row in projections if row['role'] in TERMS and cv.text_values(row)]
            cv.require(all(cv.text_values(row) == {expected} and 'VISIBLE' in row['states']
                           and 'EDITABLE' not in row['states'] for row in textual), reason)
            cv.require(all(cv.descendant(parent, child) for parent, child in zip(textual, textual[1:])), reason)
        for row in rows:
            cv.require('EDITABLE' not in row['states'], reason)
            if cv.text_values(row):
                if row['role'] in TERMS:
                    cv.require(any(row == parent or cv.descendant(parent, row) for parent, _ in values), reason)
                elif not cv.children(rows, row):
                    cv.require(False, reason)
    return result


def inspected_file(tree, seed, version, byte_length, confirmed=None, comparison=False):
    reason = 'panta-cv-file-inspect'
    action = 'Back to file check' if comparison else 'Compare saved text'
    control = cv.unique(cv.named_controls(tree, action_label(action, version), cv.BUTTONS), reason)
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


def visible_file_binding(groups):
    return tuple((label, tuple(frozenset(cv.text_values(row)) for row in rows))
                 for label, rows in groups.items() if label not in ('compare', 'back'))


def passage_projection(rows, expected, reason):
    projections = [row for row in rows if row['role'] in cv.VALUES and cv.text_values(row) == {expected}]
    cv.require(bool(projections) and all('VISIBLE' in row['states'] and 'EDITABLE' not in row['states']
                                       for row in projections), reason)
    # One paragraph can be represented at several levels. Two sibling
    # projections are independent occurrences, even with identical text.
    cv.require(all(cv.descendant(parent, child) for parent, child in zip(projections, projections[1:])), reason)
    return projections


def passage_nodes(item, rows, words, source, position):
    cv.require(not any('EDITABLE' in row['states'] or row['role'] in (*cv.BUTTONS, *cv.CHECKBOXES, 'entry')
                       for row in rows), COMPARE_PARAGRAPH)
    text = passage_projection(rows, words, COMPARE_PARAGRAPH)
    attribution = passage_projection(rows, source, COMPARE_ATTRIBUTION)
    cv.require(rows.index(text[-1]) < rows.index(attribution[0]) and
               not any(cv.descendant(word, caption) or cv.descendant(caption, word)
                       for word in text for caption in attribution), COMPARE_ATTRIBUTION)
    markers = []
    for row in rows:
        values = cv.text_values(row)
        explicit_marker = row['role'] in ('list marker', 'list item marker')
        # AT-SPI also maps native ordered-list markers to text/static nodes.
        # This can identify only an independent leading ordinal of this item.
        text_marker = row['role'] in ('text', 'static') and values == {f'{position}.'}
        if explicit_marker or text_marker:
            cv.require('VISIBLE' in row['states'] and values in ({f'{position}.'}, {str(position)})
                       and row['address'][:-1] == item['address'] and not cv.children(rows, row)
                       and rows.index(row) < rows.index(text[0]), COMPARE_PARAGRAPH)
            markers.append(row)
        elif row['role'] in cv.VALUES and values:
            cv.require(row in text or row in attribution, COMPARE_PARAGRAPH)
        elif row['role'] == 'paragraph' and not values:
            cv.require(bool(cv.children(rows, row)), COMPARE_PARAGRAPH)
        elif row['role'] not in cv.VALUES and values and not cv.children(rows, row):
            cv.require(False, COMPARE_PARAGRAPH)
    cv.require(len(markers) <= 1, COMPARE_PARAGRAPH)

    def painted(projections):
        return next((row for row in reversed(projections) if row['rect'] and min(row['rect'][2:]) > 0), projections[-1])

    return [painted(text), painted(attribution)]


def comparison_details(tree, seed, version, bound_file=None):
    status = cv.exact_value(tree, MATCHES, COMPARE_STATUS)
    back = cv.unique(cv.named_controls(tree, action_label('Back to file check', version), cv.BUTTONS), COMPARE_STATUS)
    confirmed_message = f'File confirmed · {FILENAME} · Version {version}. This check verifies the file only.'
    file_status = cv.exact_value(tree, confirmed_message, COMPARE_STATUS)
    cv.require(cv.text_values(status) == {MATCHES} and cv.text_values(file_status) == {confirmed_message}, COMPARE_STATUS)
    if bound_file is not None:
        byte_length, confirmed, expected_binding = bound_file
        try:
            actual = inspected_file(tree, seed, version, byte_length, confirmed, comparison=True)
        except cv.CheckFailure:
            raise cv.CheckFailure(COMPARE_STATUS) from None
        cv.require(visible_file_binding(actual) == expected_binding, COMPARE_STATUS)
    heading = cv.exact_value(tree, 'Text sources', COMPARE_SOURCES, {'heading'})
    cv.require(cv.text_values(heading) == {'Text sources'}, COMPARE_SOURCES)
    cv.require(tree.index(file_status) < tree.index(back) < tree.index(status) < tree.index(heading), COMPARE_LIST)
    area = tree[tree.index(status) + 1:tree.index(heading)]
    owner = cv.unique([row for row in area if row['role'] == 'list'], COMPARE_LIST)
    cv.require('VISIBLE' in owner['states'] and 'EDITABLE' not in owner['states'] and
               not cv.descendant(status, owner) and not cv.descendant(back, owner), COMPARE_LIST)
    for row in area:
        if row == owner or cv.descendant(owner, row):
            continue
        if cv.descendant(status, row):
            cv.require(cv.text_values(row) in (set(), {MATCHES}) and 'EDITABLE' not in row['states'], COMPARE_LIST)
        elif not (cv.descendant(row, owner) or cv.descendant(row, heading)):
            cv.require(not cv.text_values(row), COMPARE_LIST)
    owned = cv.children(tree, owner)
    cv.require(all(row in area for row in owned) and len({row['address'] for row in (owner, *owned)}) == len(owned) + 1,
               COMPARE_LIST)
    items = [row for row in owned if row['role'] == 'list item']
    cv.require(len(items) == 5 and all('VISIBLE' in item['states'] and 'EDITABLE' not in item['states']
                                     for item in items) and
               not any(cv.descendant(parent, child) for parent in items for child in items), COMPARE_LIST)
    cv.require([item['address'] for item in items] == sorted(item['address'] for item in items), COMPARE_LIST)
    cv.require(all(row in items or any(cv.descendant(item, row) for item in items) or
                   (not cv.text_values(row) and any(cv.descendant(row, item) for item in items))
                   for row in owned), COMPARE_LIST)
    expected = [(cv.publication(seed, 'chosen')['title'], 'Opportunity'),
                (cv.ORIGINAL, 'Profile fact 1'), (cv.ORIGINAL, 'Profile fact 1'),
                (cv.ORIGINAL, 'Profile fact 2'), (cv.REVISED, 'Profile fact 2')]
    groups = {'status': [status], 'back': [back], 'file-status': [file_status], 'source-heading': [heading]}
    for index, (item, (words, source)) in enumerate(zip(items, expected), 1):
        rows = cv.children(tree, item)
        groups[f'paragraph-{index}'] = passage_nodes(item, rows, words, source, index)
    a, b = seed['facts']
    pairs = [('Profile fact 1', b['id']), ('Fact revision', b['revision']),
             ('Profile fact 2', a['id']), ('Fact revision', a['revision'])]
    for index, (_, _, values) in enumerate(paired_details(tree, 'Text sources', pairs, COMPARE_SOURCES, strict=True)):
        groups[f'source-{index}'] = values
    identity = (owner['address'], tuple(item['address'] for item in items), heading['address'],
                tuple((name, tuple((node['address'], node['role']) for node in nodes)) for name, nodes in groups.items()))
    return identity, groups


def read_comparison(window, seed, version, bound_file=None):
    last_failure = COMPARE_STATUS

    def ready(tree):
        nonlocal last_failure
        try:
            comparison_details(tree, seed, version, bound_file)
            return True
        except cv.CheckFailure as failed:
            last_failure = str(failed)
            return False

    try:
        initial = window.wait(ready, COMPARE_STATUS)
    except cv.CheckFailure as failed:
        if str(failed) == COMPARE_STATUS:
            raise cv.CheckFailure(last_failure) from None
        raise
    identity, groups = comparison_details(initial, seed, version, bound_file)
    required = set(groups)
    seen = set()

    def collect(tree, viewport):
        current, current_groups = comparison_details(tree, seed, version, bound_file)
        cv.require(current == identity, COMPARE_LIST)
        seen.update(name for name, rows in current_groups.items() if all(cv.in_view(row, viewport) for row in rows))

    window.scan(collect, lambda: seen == required, COMPARE_VISIBLE)
    cv.require(seen == required, COMPARE_VISIBLE)


def inspect_and_compare(window, seed, version, byte_length, prefix, mark, confirmed=None):
    reason = 'panta-cv-file-inspect'
    cv.activate(window, action_label('Inspect exported CV', version), reason)
    binding = None

    def file_groups(tree):
        nonlocal binding
        result = inspected_file(tree, seed, version, byte_length, confirmed)
        observed = visible_file_binding(result)
        cv.require(binding is None or binding == observed, reason)
        binding = observed
        return result

    cv.read_groups(window, file_groups, reason)
    mark(prefix + '-file-inspected')
    cv.require(binding is not None, reason)
    cv.activate(window, action_label('Compare saved text', version), COMPARE_ACTIVATION)
    read_comparison(window, seed, version, (byte_length, confirmed, binding))
    mark(prefix + '-saved-text-compared')
    reason = 'panta-cv-file-return'
    cv.activate(window, action_label('Back to file check', version), reason, reverse=True)
    cv.arrived_named(window, action_label('Compare saved text', version), cv.BUTTONS, reason)
    cv.activate(window, action_label('Back', version), reason, reverse=True)
    cv.arrived_named(window, action_label('Inspect exported CV', version), cv.BUTTONS, reason)
    cv.require(not cv.named_controls(window.snapshot(), action_label('Compare saved text', version), cv.BUTTONS), reason)
    mark(prefix + '-file-closed')


def reference_cue(value):
    """The short ending, or whole reference, which History puts in a saved review's name."""
    endings = [f'ending {re.escape(value[-size:])}' for size in range(4, len(value))]
    return '(?:' + '|'.join([*endings, re.escape(value)]) + ')'


def history_controls(tree, seed, confirmed):
    """History actions for this recorded CV, proved by the full references listed beside them."""
    observation = cv.publication(seed, 'chosen')
    title = observation['title']
    # The synthetic title is short enough for History to name it in full.
    name = re.compile(fr'Open CV review · {re.escape(title)} · File recorded(?: · (?:Original|Different) section order)?'
                      fr' · Version {reference_cue(confirmed.file_version)}'
                      fr'(?: · Review {reference_cue(confirmed.saved_operation)})? · {re.escape(FILENAME)}')
    lines = (f'File version {confirmed.file_version}', f'Review ID {confirmed.saved_operation}',
             f'CV variant · {title}', f'Filename {FILENAME}', f'Source {cv.identity(observation)}')
    result = []
    for control in cv.named_controls(tree, name, cv.BUTTONS):
        owner = cv.nearest_item(tree, control)
        if owner and all(len(cv.readonly(cv.children(tree, owner), line)) == 1 for line in lines):
            result.append(control)
    return result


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
