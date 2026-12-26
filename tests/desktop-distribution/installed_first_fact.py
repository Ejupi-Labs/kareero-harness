"""Observe an unchanged application and its first career fact through the real keyboard."""

from collections import defaultdict
import re
import time

from installed_form_reader import FIRST_FACT_READER_FAILURES, form_observation, tree_index
from installed_packet_question import field_candidates, field_choices, owns_keyboard


NAME = "Synthetic Applicant"
CONTACT = "Practice contact"
NAME_QUESTION = "Name (optional)"
CONTACT_QUESTION = "Contact details (optional)"
MOTIVATION_QUESTION = "Why are you applying?"
APPROVAL = "I approve this motivation for the letter"
CONTRIBUTION_QUESTION = "What did you do?"
SOURCE_QUESTION = "Source reference"
ADD = "Add a career fact"
RESUME = "Resume career fact"
RETAINED = "Your unfinished fact is kept while this app is open. Finish it before choosing whether to include it."
GUIDANCE = "Both documents need a confirmed project or job. Add one to your profile, then choose whether to include it."
EMPTY_RETURN = "Your answers are here. Resume your unfinished fact when you are ready."
PROFILE_NOTICE = "Your application stays open. Confirming a fact saves it to Career profile only."
STAGES = ("packet-opened-without-fact", "application-answers-approved", "fact-draft-entered",
          "application-returned-empty", "fact-draft-resumed", "fact-reviewed", "fact-confirmed",
          "application-returned-unchecked", "fact-explicitly-included")
FIELD_REASONS = ("name", "contact", "motivation", "approval", "contribution", "source", "include", "cv", "letter", "wording")
FAILURES = {"first-fact-identity", "first-fact-empty", "first-fact-return", "first-fact-profile", "first-fact-review",
            "first-fact-confirm", "first-fact-documents", "first-fact-values", "first-fact-include"}
FAILURES.update("first-fact-field-" + field + suffix for field in FIELD_REASONS for suffix in (
    "", "-control", "-name", "-relation", "-role", "-state", "-duplicate", "-focus", "-clipped",
    "-already-selected", "-key", "-entry", "-readback"))
FAILURES.update(FIRST_FACT_READER_FAILURES)
ENTRIES = ("entry", "text")
CHECKBOXES = ("check box",)


def expected_documents(title, contribution, motivation):
    return ((('title', NAME), ('body', CONTACT), ('heading', title), ('heading', 'Project'), ('body', contribution)),
            (('title', 'Application for ' + title), ('body', 'Dear hiring team,'), ('body', motivation),
             ('body', contribution), ('body', 'Thank you for considering my application.'), ('body', NAME), ('body', CONTACT)))


def exact_field(rows, label, roles, require, reason="first-fact-values"):
    candidates = field_candidates(rows, label)
    choices = field_choices(rows, label, roles)
    require(len(candidates) == len(choices) == 1 and choices[0] is candidates[0], reason)
    return choices[0]


def verify_application_values(rows, motivation, require):
    answers = {}
    for label, value in ((NAME_QUESTION, NAME), (CONTACT_QUESTION, CONTACT), (MOTIVATION_QUESTION, motivation)):
        answers[label] = exact_field(rows, label, ENTRIES, require)
        require(answers[label]['text'] == value, "first-fact-values")
    answers[APPROVAL] = exact_field(rows, APPROVAL, CHECKBOXES, require)
    require('CHECKED' in answers[APPROVAL]['states'], "first-fact-values")
    return answers


def in_view(row, viewport):
    rect = row.get('rect')
    if not rect or not {'VISIBLE', 'SHOWING'} <= row['states']:
        return False
    x, y, width, height = rect
    left, top, view_width, view_height = viewport
    return (width > 0 and height > 0 and left <= x and top <= y and
            x + width <= left + view_width and y + height <= top + view_height)


def include_choices(rows):
    return [row for row in rows if row['role'] == 'check box' and
            any(value.startswith('Include ') for value in (row['name'], row.get('labelled_by', '')))]


def require_include(rows, contribution, require, *, checked=False):
    target = exact_field(rows, 'Include ' + contribution, CHECKBOXES, require)
    approval = exact_field(rows, APPROVAL, CHECKBOXES, require)
    visible_choices = [row for row in rows if row['role'] == 'check box' and 'VISIBLE' in row['states']]
    require((checked or len(visible_choices) == 2) and target in visible_choices and approval in visible_choices
            and include_choices(rows) == [target] and ('CHECKED' in target['states']) == checked,
            'first-fact-include')
    return target


def require_initial_include(rows, contribution, viewport, require):
    target = require_include(rows, contribution, require)
    require(owns_keyboard(rows, target) and in_view(target, viewport), 'first-fact-include')
    return target


def observed_text(row):
    return {value for value in (row['name'], row['text']) if value}


def require_return_evidence(packet, values, require, reason="first-fact-identity"):
    expected = set(values)
    observed = set()
    text_roles = {'heading', 'paragraph', 'description value', 'static', 'text', 'section-text'}
    inline_roles = {'static', 'text', 'section-text'}
    visible = [row for row in packet if 'VISIBLE' in row['states'] and 'EDITABLE' not in row['states']]
    children = defaultdict(list)
    for row in visible:
        children[row['parent']].append(row)

    paragraphs = {}
    inline_ids = set()
    for row in visible:
        parts = children[row['id']]
        if row['role'] == 'paragraph' and parts and all(
            part['role'] in inline_roles and observed_text(part) and not children[part['id']] for part in parts
        ):
            paragraphs[row['id']] = parts
            inline_ids.update(part['id'] for part in parts)

    for row in visible:
        if row['role'] not in text_roles or row['id'] in inline_ids:
            continue
        representations = observed_text(row)
        parts = paragraphs.get(row['id'], ())
        ambiguous = any(len(observed_text(part)) != 1 for part in parts)
        if parts:
            # Join each channel within its own paragraph. A complete parent
            # representation and any complete child representation must agree.
            inline = {' '.join(part[channel] or part[other] for part in parts)
                      for channel, other in (('name', 'text'), ('text', 'name'))}
            if not ambiguous:
                full = next(iter(inline))
                # An embedded object marker can stand for one of the held
                # inline children when its expansion reproduces the full text.
                representations = {
                    full if value.count('\ufffc') == 1 and any(
                        value.replace('\ufffc', next(iter(observed_text(part)))) == full for part in parts
                    ) else value for value in representations
                }
            representations.update(inline)
        if expected.intersection(representations):
            require(len(representations) == 1 and not ambiguous, reason)
            observed.update(representations)
    require(expected <= observed, reason)


def returned_packet(rows, fields, require):
    reason = "first-fact-identity"
    try:
        index = tree_index(rows)
    except ValueError:
        require(False, reason)
    headings = [row for row in rows if row['role'] == 'heading' and 'VISIBLE' in row['states']
                and observed_text(row) == {'Application packet'}]
    require(len(headings) == 1 and headings[0]['parent'] is not None, reason)
    owner = headings[0]['parent']

    def ancestors(row):
        while row['parent'] is not None:
            row = index[row['parent']]
            yield row['id']

    def nearest_document(row):
        return next((key for key in (row['id'], *ancestors(row))
                     if index[key]['role'] == 'document web'), None)

    document = nearest_document(headings[0])
    require(document is not None, reason)
    packet = [row for row in rows if owner in ancestors(row) and nearest_document(row) == document]
    members = {row['id'] for row in packet}
    require(all(row['id'] in members for row in fields.values()), reason)

    # Each fresh reader assigns new row IDs. Compare the controls' structural
    # positions under the verified headings, keeping row IDs snapshot-local.
    sibling_count = defaultdict(int)
    slots = {}
    for row in rows:
        parent = row['parent']
        slots[row['id']] = (row['role'], sibling_count[parent])
        sibling_count[parent] += 1
    positions = tuple(tuple(slots[key] for key in (row['id'], *ancestors(row))) for row in fields.values())
    return packet, positions


def read_confirmed_return(window, identity, contribution, motivation, mark, require):
    include = 'Include ' + contribution
    approval = (APPROVAL, 'approval')
    decisions = (approval, (MOTIVATION_QUESTION, 'motivation'), (CONTACT_QUESTION, 'contact'), (NAME_QUESTION, 'name'))

    def observe(rows, label, suffix, *, initial=False, checked=False):
        if initial:
            choice = require_initial_include(rows, contribution, window.client(), require)
        else:
            choice = require_include(rows, contribution, require, checked=checked)
        fields = verify_application_values(rows, motivation, require)
        fields[include] = choice
        packet, positions = returned_packet(rows, fields, require)
        identity(rows, packet)
        if not initial:
            target = fields[label]
            reason = "first-fact-field-" + suffix
            require(owns_keyboard(rows, target), reason + '-focus')
            require(in_view(target, window.client()), reason + '-clipped')
        return positions

    with form_observation(window):
        # The first snapshot containing a choice must already show its real
        # focus. No movement or extra native read can repair that observation.
        rows = window.wait(include_choices, 'first-fact-include')
        deadline = time.monotonic() + 28
        original = observe(rows, include, 'include', initial=True)

        def arrive(label, suffix):
            reason = "first-fact-field-" + suffix
            require(time.monotonic() < deadline, reason + '-focus')
            positions = observe(window.snapshot(), label, suffix)
            require(positions == original, 'first-fact-identity')
            require(time.monotonic() < deadline, reason + '-focus')

        for key, stops in (('shift+Tab', decisions), ('Tab', (*reversed(decisions[:-1]), (include, 'include')))):
            for label, suffix in stops:
                reason = "first-fact-field-" + suffix + '-focus'
                require(time.monotonic() < deadline, reason)
                window.key(key, reason)
                time.sleep(0.15)
                arrive(label, suffix)

        mark(STAGES[7])
        arrive(include, 'include')
        window.key('space', 'first-fact-field-include-key')
        time.sleep(0.15)
        # Activating Include publishes additional wording controls. Check the
        # original choice directly and leave the wording readback to its caller.
        positions = observe(window.snapshot(), include, 'include', checked=True)
        require(positions == original, 'first-fact-identity')


def empty_application(window, require, *, returned=False, check_answers=False, reason="first-fact-empty"):
    expected = RESUME if returned else ADD
    window.observe('What experience supports this application?', RETAINED if returned else GUIDANCE,
                   reason=reason)
    if returned:
        window.observe(EMPTY_RETURN, reason='first-fact-return')
    window.expect(expected, reason=reason)
    with form_observation(window, diagnostic="first-fact-return-empty-reader" if returned else None):
        rows = window.snapshot()
        approval = exact_field(rows, APPROVAL, CHECKBOXES, require, reason if check_answers else "first-fact-values")
        checked_controls = [row for row in rows if row['role'] == 'check box' and 'VISIBLE' in row['states']]
        actions = [row['name'] for row in rows if row['role'] in ('push button', 'button')
                   and row['name'] in (ADD, RESUME, 'Review fact save')
                   and {'VISIBLE', 'ENABLED', 'SENSITIVE'} <= row['states']]
        require(checked_controls == [approval] and not include_choices(rows) and actions == [expected],
                reason)
        if check_answers:
            for label in (NAME_QUESTION, CONTACT_QUESTION, MOTIVATION_QUESTION):
                require(exact_field(rows, label, ENTRIES, require, reason)['text'] == '', reason)
            unavailable = re.compile(r"Open saved version [0-9]+|Start a new version|Save reviewed version|"
                                     r"Check this save|Retry the same save|Export Word documents|Saved versions")
            require('CHECKED' not in approval['states'] and not any(
                row['role'] in ('push button', 'button', 'heading') and 'VISIBLE' in row['states']
                and unavailable.fullmatch(row['name']) for row in rows), reason)


def field_value(window, label, value, reason, require):
    node = window.focus(label, ENTRIES, reason)
    require(node['text'] == value, reason + '-readback')


def read_answers(window, motivation, require, *, diagnostic=None):
    with form_observation(window, diagnostic=diagnostic):
        verify_application_values(window.snapshot(), motivation, require)
        for label, value, suffix in ((NAME_QUESTION, NAME, 'name'), (CONTACT_QUESTION, CONTACT, 'contact'),
                                     (MOTIVATION_QUESTION, motivation, 'motivation')):
            field_value(window, label, value, 'first-fact-field-' + suffix, require)
        approval = window.focus(APPROVAL, CHECKBOXES, 'first-fact-field-approval')
        require('CHECKED' in approval['states'], 'first-fact-values')


def profile_editor(window, goal, title):
    window.observe(goal + ' · ' + title, PROFILE_NOTICE, 'Add a fact', reason='first-fact-profile')
    window.expect('Back to application', reason='first-fact-profile')


def first_fact(window, identity, returned_identity, goal, title, contribution, source, motivation, mark, require):
    identity()
    empty_application(window, require)
    mark(STAGES[0])
    with form_observation(window):
        for label, value, suffix in ((NAME_QUESTION, NAME, 'name'), (CONTACT_QUESTION, CONTACT, 'contact'),
                                     (MOTIVATION_QUESTION, motivation, 'motivation')):
            field_value(window, label, '', 'first-fact-field-' + suffix, require)
            window.type(label, value, 'first-fact-field-' + suffix)
        window.toggle(APPROVAL, 'first-fact-field-approval')
        verify_application_values(window.snapshot(), motivation, require)
    mark(STAGES[1])

    identity()
    window.click(ADD, 'first-fact-profile')
    profile_editor(window, goal, title)
    window.select_first('Type', 'Project', 'first-fact-profile')
    with form_observation(window):
        field_value(window, CONTRIBUTION_QUESTION, '', 'first-fact-field-contribution', require)
        window.type(CONTRIBUTION_QUESTION, contribution, 'first-fact-field-contribution')
        field_value(window, SOURCE_QUESTION, '', 'first-fact-field-source', require)
    mark(STAGES[2])
    window.click('Back to application', 'first-fact-return')
    empty_application(window, require, returned=True)
    identity()
    read_answers(window, motivation, require, diagnostic="first-fact-return-answers-reader")
    mark(STAGES[3])

    identity()
    window.click(RESUME, 'first-fact-profile')
    profile_editor(window, goal, title)
    with form_observation(window):
        field_value(window, CONTRIBUTION_QUESTION, contribution, 'first-fact-field-contribution', require)
        field_value(window, SOURCE_QUESTION, '', 'first-fact-field-source', require)
        window.type(SOURCE_QUESTION, source, 'first-fact-field-source')
    mark(STAGES[4])
    window.click('Review fact', 'first-fact-review')
    window.expect('Confirm and save', reason='first-fact-review')
    window.observe('Review fact', 'Project', contribution, source, 'Not yet confirmed', reason='first-fact-review')
    mark(STAGES[5])
    window.click('Confirm and save', 'first-fact-confirm')
    window.expect('Add a fact', reason='first-fact-confirm')
    window.observe('Confirmed by you', 'Project', contribution, source, reason='first-fact-confirm')
    mark(STAGES[6])
    window.click('Back to application', 'first-fact-return')

    read_confirmed_return(window, returned_identity, contribution, motivation, mark, require)
    with form_observation(window):
        field_value(window, 'CV wording', contribution, 'first-fact-field-cv', require)
        field_value(window, 'Cover letter wording', contribution, 'first-fact-field-letter', require)
    mark(STAGES[8])


def observe_document_pair(window, title, contribution, motivation, require):
    cv, letter = expected_documents(title, contribution, motivation)
    expected = {'CV': cv, 'Cover letter': letter}
    seen = set()

    def collect(rows, viewport):
        section = None
        last = -1
        for row in rows:
            values = {row['name'], row['text']}
            if row['role'] == 'heading' and 'VISIBLE' in row['states']:
                for name in expected:
                    if name in values:
                        section, last = name, -1
                if 'Saved versions' in values:
                    section = None
            if section is None:
                continue
            for index, (style, text) in enumerate(expected[section]):
                roles = {'paragraph', 'section', 'section-text'} if style == 'body' else {'heading'}
                if text in values and row['role'] in roles and 'VISIBLE' in row['states']:
                    require(index >= last, 'first-fact-documents')
                    last = index
                    if in_view(row, viewport):
                        seen.add((section, index))

    required = {(name, index) for name, paragraphs in expected.items() for index in range(len(paragraphs))}
    window.scan(collect, lambda: required <= seen, 'first-fact-documents')
