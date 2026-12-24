"""Observe an unchanged application and its first career fact through the real keyboard."""

import re

from installed_form_reader import FIRST_FACT_READER_FAILURES, form_observation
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
    for label, value in ((NAME_QUESTION, NAME), (CONTACT_QUESTION, CONTACT), (MOTIVATION_QUESTION, motivation)):
        require(exact_field(rows, label, ENTRIES, require)['text'] == value, "first-fact-values")
    require('CHECKED' in exact_field(rows, APPROVAL, CHECKBOXES, require)['states'], "first-fact-values")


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


def require_initial_include(rows, contribution, viewport, require):
    target = exact_field(rows, 'Include ' + contribution, CHECKBOXES, require)
    approval = exact_field(rows, APPROVAL, CHECKBOXES, require)
    checked_controls = [row for row in rows if row['role'] == 'check box' and 'VISIBLE' in row['states']]
    require(len(checked_controls) == 2 and target in checked_controls and approval in checked_controls
            and include_choices(rows) == [target] and 'CHECKED' not in target['states'] and
            owns_keyboard(rows, target) and in_view(target, viewport), 'first-fact-include')
    return target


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


def first_fact(window, identity, goal, title, contribution, source, motivation, mark, require):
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

    # The first snapshot containing the returned choice must already show its
    # real keyboard focus and unchecked state. Do not navigate to repair focus.
    with form_observation(window):
        def returned(rows):
            if not include_choices(rows):
                return False
            require_initial_include(rows, contribution, window.client(), require)
            verify_application_values(rows, motivation, require)
            return True
        window.wait(returned, 'first-fact-include')
    identity()
    read_answers(window, motivation, require)
    mark(STAGES[7])
    with form_observation(window):
        require('CHECKED' not in exact_field(window.snapshot(), 'Include ' + contribution, CHECKBOXES, require)['states'],
                'first-fact-include')
        window.toggle('Include ' + contribution, 'first-fact-field-include')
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
