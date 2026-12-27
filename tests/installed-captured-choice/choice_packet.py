"""Read and choose the exact captured packet using installed desktop controls."""

import re

from installed_capture_records import CONTRIBUTION, MOTIVATION, SOURCE
from installed_desktop_window import (
    BUTTONS, CHECKBOXES, ENTRIES, VISIBLE_TEXT_ROLES, controls, in_view, normalize, require, text_values,
)
from installed_first_fact import exact_field
from installed_form_reader import form_observation

from choice_headings import read_headings
from choice_owners import OwnerFailure, verify_indexed_history
from choice_stages import COLD_STEPS, FAILURES, ORIGINAL_STEPS, REVISION_STEPS, SELECTED_STEPS
from choice_listing import (
    GROUP, STAMP, direct_action, foreign_receipt_visible, identity_values, linked_focus, selected_reference,
)
from choice_records import CURRENT_MOTIVATION
from installed_inbox_receipts import GOAL


AGENT_OPENER = 'Prepare or reopen CV and letter'
REVIEW = 'Review CV and cover letter'
SAVE = 'Save reviewed version'
USE = 'Use this version in agent session'
QUESTION = 'Why are you applying?'
APPROVE_MOTIVATION = 'I approve this motivation for the letter'
APPROVE_WORDING = 'I confirm my revised wording matches this fact'
CHANGED_CHOICE = 'The previously selected Browser listing is no longer the current choice for this session.'


def direct_packet_opener(first, second):
    assess = direct_action(second, first)
    prefix = 'Assess for this goal'
    require(assess.startswith(prefix + ' for '), 'choice-packet-open')
    return AGENT_OPENER + assess[len(prefix):]


def exact_text(row):
    return {normalize(text) for text in text_values(row) if normalize(text)}


def shown_text(rows):
    return {value for row in rows if row['role'] in VISIBLE_TEXT_ROLES and 'VISIBLE' in row['states']
            for value in exact_text(row)}


def agent_choice(rows, first, second, version):
    if not selected_reference(rows, second, first):
        return False
    candidates = controls(rows, AGENT_OPENER, BUTTONS)
    if len(candidates) != 1:
        return False
    wording = (f'Choose a reviewed version for {second.title}.' if version is None
               else f'Selected reviewed version {version} for {second.title}.')
    description = normalize(candidates[0].get('description', ''))
    reference = 'Reference ' + second.receipt_id
    if (wording not in description or not re.search(re.escape(reference) + r'(?![A-Za-z0-9-])', description)
            or any(value in description for value in identity_values(first))):
        return False
    visible = shown_text(rows)
    alternatives = {value for value in visible
                    if value.startswith(('Choose a reviewed version for ', 'Selected reviewed version '))}
    return (alternatives == {wording} and not any(CHANGED_CHOICE in value for value in visible)
            and (version is None or '1 confirmed fact' in visible))


def selected(rows, first, second):
    return agent_choice(rows, first, second, 2)


def contains_identity(rows, first, second):
    headings = [row for row in rows if row['role'] == 'heading' and 'VISIBLE' in row['states']
                and 'Application packet' in exact_text(row)]
    if len(headings) != 1 or foreign_receipt_visible(rows, first):
        return False
    required = {'Application packet', GOAL + ' · Browser', second.title, 'Captured ' + second.observed_at,
                'Receipt ' + second.receipt_id}
    return required <= shown_text(rows)


def packet_identity(window, first, second, *, original_link=False):
    reason = 'choice-packet-identity'
    window.wait(lambda rows: contains_identity(rows, first, second), reason)
    window.observe('Application packet', GOAL + ' · Browser', second.title, 'Captured ' + second.observed_at,
                   'Receipt ' + second.receipt_id, reason=reason)
    require(contains_identity(window.snapshot(), first, second), reason)
    if original_link:
        window.disclose('Original listing', reason)
        window.observe(second.url, reason=reason)
        require(contains_identity(window.snapshot(), first, second), reason)


def document_spec(title, motivation):
    return (
        ('CV', (('heading', 'Curriculum vitae'), ('heading', title), ('heading', 'Project'),
                ('body', CONTRIBUTION))),
        ('Cover letter', (('heading', 'Application for ' + title), ('body', 'Dear hiring team,'),
                          ('body', motivation), ('body', CONTRIBUTION),
                          ('body', 'Thank you for considering my application.'))),
    )


def document_observation(rows, viewport, title, motivation):
    """Match the two separate visible document projections, in typed order."""
    expected = document_spec(title, motivation)
    groups = []
    section = None
    for row in rows:
        if 'VISIBLE' not in row['states']:
            continue
        role = row['role']
        values = exact_text(row)
        if role == 'heading' and values & {'CV', 'Cover letter'}:
            require(len(groups) < len(expected) and values == {expected[len(groups)][0]}, 'choice-packet-documents')
            section = []
            groups.append(section)
            continue
        if section is None:
            continue
        if (role in BUTTONS or role == 'heading' and 'Saved versions' in values
                or {'Version 1 · Earlier copy', 'Version 1 · Latest saved', 'Version 2 · Latest saved'} & values):
            section = None
            continue
        if not values or role not in ('heading', 'paragraph', 'section-text', 'section'):
            continue
        if role == 'section' and not values <= {line for _, paragraphs in expected for _, line in paragraphs}:
            # Structural containers can expose aggregate text; their paragraph
            # and heading carriers below must independently prove each line.
            continue
        require(len(values) == 1, 'choice-packet-documents')
        value = next(iter(values))
        line = ('heading' if role == 'heading' else 'body', value)
        if section and section[-1][0] == line:
            line, visible, carriers, rectangle = section[-1]
            require(role not in carriers and row.get('rect') == rectangle, 'choice-packet-documents')
            section[-1] = (line, visible or in_view(row, viewport), carriers | {role}, rectangle)
        else:
            section.append((line, in_view(row, viewport), {role}, row.get('rect')))
    require(len(groups) == len(expected), 'choice-packet-documents')
    observed = set()
    for (name, lines), group in zip(expected, groups):
        require(tuple(line for line, _, _, _ in group) == lines, 'choice-packet-documents')
        observed.update((name, index) for index, (_, visible, _, _) in enumerate(group) if visible)
    return observed


def read_wording(window, first, second, motivation):
    reason = 'choice-packet-documents'
    seen = set()
    required = {(name, index) for name, lines in document_spec(second.title, motivation) for index in range(len(lines))}

    def collect(rows, viewport):
        require(contains_identity(rows, first, second), 'choice-packet-identity')
        seen.update(document_observation(rows, viewport, second.title, motivation))

    window.scan(collect, lambda: seen == required, reason)
    evidence = 'choice-packet-evidence'
    window.disclose('Evidence used in this version', evidence)
    expression = re.compile(re.escape(CONTRIBUTION + ' — ' + SOURCE + ' · confirmed ') + STAMP)
    evidence_seen = set()

    def collect_evidence(rows, viewport):
        require(contains_identity(rows, first, second), 'choice-packet-identity')
        evidence_seen.update(value for row in rows if row['role'] in VISIBLE_TEXT_ROLES and in_view(row, viewport)
                             for value in exact_text(row) if expression.fullmatch(value))

    window.scan(collect_evidence, lambda: len(evidence_seen) == 1, evidence)


def saved_title(version, latest):
    return f'CV and letter · Version {version} · ' + ('Latest saved' if latest else 'Earlier copy')


def read_saved(window, first, second, version, latest, motivation, *, expected_time=None):
    heading = saved_title(version, latest)
    window.wait(lambda rows: heading in shown_text(rows), 'choice-packet-time')
    packet_identity(window, first, second)
    read_wording(window, first, second, motivation)
    times = set()
    expression = re.compile(r'Saved (' + STAMP + r') · evidence reviewed ' + STAMP)

    def capture_time(rows, viewport):
        require(contains_identity(rows, first, second), 'choice-packet-identity')
        visible = shown_text(rows)
        require(heading in visible and not any(
            item.startswith('CV and letter · Version ') and item != heading for item in visible), 'choice-packet-time')
        times.update(match[1] for row in rows if row['role'] in VISIBLE_TEXT_ROLES and in_view(row, viewport)
                     for value in exact_text(row) if (match := expression.fullmatch(value)))
        require(len(times) <= 1, 'choice-packet-time')

    window.scan(capture_time, lambda: len(times) == 1, 'choice-packet-time')
    require(len(times) == 1, 'choice-packet-time')
    when, = times
    require(expected_time is None or when == expected_time, 'choice-packet-time')
    return when


HISTORY_CONTROLS = 'choice-packet-history-controls'
HISTORY_DATE = 'choice-packet-history-date'
HISTORY_SELECTION = 'choice-packet-history-selection'
HISTORY_MARKER = 'choice-packet-history-marker'
MARKER_PARENT = HISTORY_MARKER + '-parent'
MARKER_PLACEMENT = HISTORY_MARKER + '-placement'
MARKER_VERSION = HISTORY_MARKER + '-version'
MARKER_VISIBLE = HISTORY_MARKER + '-visible'
MARKER_REPEATED = HISTORY_MARKER + '-repeated'
MARKER_ABSENCE = HISTORY_MARKER + '-absence'
HISTORY_OPENED = 'choice-packet-history-opened'
SELECTED_IN_AGENT = 'Selected in Agent'
OPEN_VERSION = re.compile(r'Open saved version [0-9]+')
DATE_PHRASE = re.compile(r'(?:Latest|Saved) · ' + STAMP)
SELECTION_PHRASE = re.compile(re.escape(SELECTED_IN_AGENT) + r' · Version [0-9]+')
BARE_TIME = re.compile(STAMP)


def history(rows, versions):
    named = [node for node in rows if node['role'] in BUTTONS and 'VISIBLE' in node['states']
             and OPEN_VERSION.fullmatch(node['name'])]
    return (tuple(node['name'] for node in named) == tuple('Open saved version ' + str(version) for version in versions)
            and controls(rows, OPEN_VERSION, BUTTONS) == named)


def verify_description(button, date, when, selected):
    value = normalize(button.get('description', ''))
    require(0 < len(value) <= 512, HISTORY_DATE)
    dates = markers = 0
    last = None
    while value:
        portion = DATE_PHRASE.match(value)
        if portion:
            require(portion[0] == date and dates < 2, HISTORY_DATE)
            dates += 1
            last = 'date'
        else:
            portion = BARE_TIME.match(value)
            if portion:
                # The stock relation walker includes the time child after
                # its complete date caption. A bare time never owns a row.
                require(last == 'date' and portion[0] == when, HISTORY_DATE)
                last = 'time'
            else:
                portion = SELECTION_PHRASE.match(value)
                if portion:
                    require(dates > 0 and portion[0] == selected and markers < 2, HISTORY_SELECTION)
                    markers += 1
                    last = 'marker'
                else:
                    require(False, HISTORY_SELECTION if value.startswith(SELECTED_IN_AGENT) else HISTORY_DATE)
        tail = value[portion.end():]
        require(not tail or tail.startswith(' ') or
                (last in ('date', 'time') and tail.startswith(SELECTED_IN_AGENT)), HISTORY_DATE)
        value = tail.lstrip()
    require(dates > 0, HISTORY_DATE)
    require((markers > 0) == bool(selected), HISTORY_SELECTION)


def verify_history(rows, versions, times, *, selected_version=None):
    require(history(rows, versions), HISTORY_CONTROLS)
    require(len(times) == len(versions) and all(BARE_TIME.fullmatch(value) for value in times)
            and len(set(times)) == len(times), HISTORY_DATE)
    require(selected_version is None or selected_version in versions, HISTORY_SELECTION)
    owned = {}
    for index, (version, when) in enumerate(zip(versions, times)):
        name = f'Open saved version {version}'
        button, = controls(rows, name, BUTTONS)
        position = next(i for i, node in enumerate(rows) if node is button)
        date = f"{'Latest' if index == 0 else 'Saved'} · {when}"
        selected = f'{SELECTED_IN_AGENT} · Version {version}' if version == selected_version else None
        verify_description(button, date, when, selected)
        owned[position] = (name, date, when, selected)

    visible_dates, visible_markers = set(), {}
    active = None
    # These are the only textual projections eligible to represent the same
    # visible label. Coordinates are used privately and are never reported.
    compatible = {'text', 'section-text', 'label', 'static', 'paragraph'}

    def bounded_rect(row):
        rect = row.get('rect')
        return (type(rect) in (tuple, list) and len(rect) == 4 and
                all(type(value) is int and -100000 <= value <= 100000 for value in rect) and
                0 < rect[2] <= 100000 and 0 < rect[3] <= 100000)

    def marker_projection(position, row, kind):
        previous = visible_markers.setdefault(position, [])
        require(row['role'] in compatible and bounded_rect(row), MARKER_VISIBLE)
        if previous:
            require(len(previous) == 1, MARKER_REPEATED)
            for other, _ in previous:
                require(bounded_rect(other) and tuple(other['rect']) == tuple(row['rect']) and
                        other['role'] != row['role'], MARKER_REPEATED)
        previous.append((row, kind))

    for position, row in enumerate(rows):
        if position in owned:
            active = position
        if row['role'] in ('list item', 'heading', *BUTTONS) and position not in owned:
            active = None
        if row['role'] not in VISIBLE_TEXT_ROLES or 'VISIBLE' not in row['states']:
            continue
        values = exact_text(row)
        carriers = {value for value in values if 'Selected in' in value or value == 'Selected'}
        if row['role'] == 'list item' and position + 1 in owned:
            name, date, when, selected = owned[position + 1]
            # Object replacement is admitted only at the button/date/marker
            # child positions. Exact visible date and marker are still required.
            prefixes = ('', name, name + ' ', '\ufffc', '\ufffc ')
            dates = (date, '\ufffc')
            endings = ('',) if selected is None else ('', selected, ' ' + selected, '\ufffc', ' \ufffc')
            allowed = {prefix + item + suffix for prefix in prefixes for item in dates for suffix in endings}
            allowed.update((name, when, '\ufffc'))
            for value in values:
                require(value in allowed, MARKER_PARENT if carriers else HISTORY_DATE)
            continue
        if active not in owned or row['role'] in BUTTONS:
            require(not carriers, MARKER_PLACEMENT)
            continue

        _, date, when, selected = owned[active]
        date_parts = {date, when}
        date_prefix = date.split(' · ', 1)[0] + ' ·'
        if carriers:
            require(selected is not None, MARKER_PLACEMENT)
            caption = {date + selected, date + ' ' + selected}
            kind = None
            for value in values:
                if value in date_parts:
                    visible_dates.add(active)
                    continue
                if 'Selected in' in value and selected not in value:
                    require(False, MARKER_VERSION)
                require(value == selected or value in caption, MARKER_VISIBLE)
                current = 'selected' if value == selected else 'caption'
                require(kind is None or kind == current, MARKER_VISIBLE)
                kind = current
                if current == 'caption':
                    visible_dates.add(active)
            require(kind is not None, MARKER_VISIBLE)
            marker_projection(active, row, kind)
        else:
            # The only eligible embedded marker placeholder is a caption's
            # trailing child, and it never establishes visible selection.
            placeholder = (selected is not None and row['role'] == 'section-text' and bool(values)
                           and values <= {date + '\ufffc', date + ' \ufffc'})
            if placeholder:
                visible_dates.add(active)
                continue
            require(all(value in date_parts for value in values
                        if DATE_PHRASE.match(value) or BARE_TIME.match(value)), HISTORY_DATE)
            if values & date_parts:
                require(values <= date_parts | {date_prefix}, HISTORY_DATE)
                visible_dates.add(active)
            elif values - {date_prefix}:
                active = None
    require(visible_dates == set(owned), HISTORY_DATE)
    require(bool(visible_markers) == (selected_version is not None), MARKER_ABSENCE)


def open_version(window, version, versions, times, *, selected_version=None, indexed_restore=False):
    rows = window.wait(lambda tree: history(tree, versions), HISTORY_CONTROLS)
    verify_history(rows, versions, times, selected_version=selected_version)
    def verify_restored_owner():
        if indexed_restore:
            try:
                verify_indexed_history(window, times)
            except OwnerFailure as refused:
                require(False, refused.reason)

    heading = saved_title(version, version == versions[0])
    if heading not in shown_text(rows):
        name = 'Open saved version ' + str(version)
        window.focus(name, BUTTONS, HISTORY_CONTROLS)
        verify_restored_owner()
        rows = window.snapshot()
        verify_history(rows, versions, times, selected_version=selected_version)
        action, = controls(rows, name, BUTTONS)
        require('FOCUSED' in action['states'] and in_view(action, window.client()), HISTORY_CONTROLS)
        window.key('Return', HISTORY_CONTROLS)
    else:
        verify_restored_owner()
    result = window.wait(lambda tree: heading in shown_text(tree), HISTORY_OPENED)
    verify_opened(result, version, version == versions[0])
    verify_history(result, versions, times, selected_version=selected_version)


def verify_opened(rows, version, latest):
    heading = saved_title(version, latest)
    rendered = {value for row in rows if row['role'] == 'heading' and 'VISIBLE' in row['states']
                for value in exact_text(row) if value.startswith('CV and letter · Version ')}
    require(rendered == {heading}, HISTORY_OPENED)


def read_form(window, motivation, *, approved):
    rows = window.snapshot()
    require(exact_field(rows, QUESTION, ENTRIES, require, 'choice-packet-form')['text'] == motivation,
            'choice-packet-form')
    for name in ('CV wording', 'Cover letter wording'):
        require(exact_field(rows, name, ENTRIES, require, 'choice-packet-form')['text'] == CONTRIBUTION,
                'choice-packet-form')
    for name in ('Include ' + CONTRIBUTION, APPROVE_WORDING):
        require('CHECKED' in exact_field(rows, name, CHECKBOXES, require, 'choice-packet-form')['states'],
                'choice-packet-form')
    approval = exact_field(rows, APPROVE_MOTIVATION, CHECKBOXES, require, 'choice-packet-form')
    require(('CHECKED' in approval['states']) == approved, 'choice-packet-form')


def review_and_save(window, first, second, version, motivation, mark, reviewed_step, saved_step):
    window.click(REVIEW, 'choice-packet-form')
    window.expect(SAVE, reason='choice-packet-save')
    require('Review both documents' in shown_text(window.snapshot()), 'choice-packet-documents')
    packet_identity(window, first, second)
    read_wording(window, first, second, motivation)
    mark(reviewed_step)
    window.focus(SAVE, BUTTONS, 'choice-packet-save')
    tree = window.snapshot()
    targets = controls(tree, SAVE, BUTTONS)
    require(contains_identity(tree, first, second) and len(targets) == 1
            and 'FOCUSED' in targets[0]['states'] and in_view(targets[0], window.client()), 'choice-packet-save')
    window.key('Return', 'choice-packet-save')
    when = read_saved(window, first, second, version, True, motivation)
    mark(saved_step)
    return when


def return_to(window, button, opener):
    window.click(button, 'choice-packet-return')
    linked_focus(window, opener, 'choice-packet-return')


def save_original(window, first, second, mark):
    opener = direct_packet_opener(first, second)
    window.disclose(GROUP, 'choice-packet-open')
    window.click(opener, 'choice-packet-open')
    window.expect(REVIEW, reason='choice-packet-open')
    packet_identity(window, first, second, original_link=True)
    require(history(window.snapshot(), ()), 'choice-packet-history')
    mark(ORIGINAL_STEPS[0])
    with form_observation(window):
        window.toggle('Include ' + CONTRIBUTION, 'capture-packet-fact')
        window.type(QUESTION, MOTIVATION, 'capture-packet-motivation')
        window.toggle(APPROVE_MOTIVATION, 'capture-packet-approval')
        window.toggle(APPROVE_WORDING, 'capture-packet-approval')
        read_form(window, MOTIVATION, approved=True)
    when = review_and_save(window, first, second, 1, MOTIVATION, mark, *ORIGINAL_STEPS[1:3])
    verify_history(window.snapshot(), (1,), (when,))
    return_to(window, 'Back to listing', opener)
    mark(ORIGINAL_STEPS[3])
    return when


def revise_and_choose(window, first, second, first_at, mark):
    window.wait(lambda rows: agent_choice(rows, first, second, None), 'choice-packet-agent')
    window.click(AGENT_OPENER, 'choice-packet-open')
    packet_identity(window, first, second, original_link=True)
    open_version(window, 1, (1,), (first_at,))
    read_saved(window, first, second, 1, True, MOTIVATION, expected_time=first_at)
    verify_history(window.snapshot(), (1,), (first_at,))
    mark(REVISION_STEPS[0])
    window.click('Revise this version', 'choice-packet-form')
    window.expect(REVIEW, reason='choice-packet-form')
    with form_observation(window):
        read_form(window, MOTIVATION, approved=True)
        window.type(QUESTION, CURRENT_MOTIVATION, 'capture-packet-motivation')
        read_form(window, CURRENT_MOTIVATION, approved=False)
        window.toggle(APPROVE_MOTIVATION, 'capture-packet-approval')
        read_form(window, CURRENT_MOTIVATION, approved=True)
    mark(REVISION_STEPS[1])
    when = review_and_save(window, first, second, 2, CURRENT_MOTIVATION, mark, *REVISION_STEPS[2:4])
    window.focus(USE, BUTTONS, 'choice-packet-use')
    tree = window.snapshot()
    targets = controls(tree, USE, BUTTONS)
    verify_history(tree, (2, 1), (when, first_at))
    require(when != first_at and contains_identity(tree, first, second)
            and saved_title(2, True) in shown_text(tree) and len(targets) == 1
            and 'FOCUSED' in targets[0]['states'] and in_view(targets[0], window.client()), 'choice-packet-use')
    window.key('Return', 'choice-packet-use')
    window.wait(lambda rows: selected(rows, first, second), 'choice-packet-agent')
    mark(REVISION_STEPS[4])
    return when


def read_selected(window, first, second, first_at, second_at, mark):
    window.wait(lambda rows: selected(rows, first, second), 'choice-packet-agent')
    window.click(AGENT_OPENER, 'choice-packet-open')
    packet_identity(window, first, second, original_link=True)
    open_version(window, 2, (2, 1), (second_at, first_at), selected_version=2, indexed_restore=True)
    read_saved(window, first, second, 2, True, CURRENT_MOTIVATION, expected_time=second_at)
    mark(SELECTED_STEPS[0])
    read_headings(window, 2, True)
    tree = window.snapshot()
    require(contains_identity(tree, first, second), 'choice-packet-identity')
    verify_opened(tree, 2, True)
    verify_history(tree, (2, 1), (second_at, first_at), selected_version=2)
    mark(SELECTED_STEPS[1])
    return_to(window, 'Back to agent session', AGENT_OPENER)
    require(selected(window.snapshot(), first, second), 'choice-packet-agent')
    mark(SELECTED_STEPS[2])


def read_both(window, first, second, first_at, second_at, mark):
    opener = direct_packet_opener(first, second)
    window.disclose(GROUP, 'choice-packet-open')
    window.click(opener, 'choice-packet-open')
    packet_identity(window, first, second, original_link=True)
    for version, motivation, when, step in ((2, CURRENT_MOTIVATION, second_at, COLD_STEPS[0]),
                                            (1, MOTIVATION, first_at, COLD_STEPS[1])):
        open_version(window, version, (2, 1), (second_at, first_at))
        read_saved(window, first, second, version, version == 2, motivation, expected_time=when)
        read_headings(window, version, version == 2)
        tree = window.snapshot()
        require(contains_identity(tree, first, second), 'choice-packet-identity')
        verify_opened(tree, version, version == 2)
        verify_history(tree, (2, 1), (second_at, first_at))
        mark(step)
    return_to(window, 'Back to listing', opener)
    mark(COLD_STEPS[2])
