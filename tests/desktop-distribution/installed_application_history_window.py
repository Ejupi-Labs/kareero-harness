"""Read the same saved introduction before reporting any personal outcome."""

from contextlib import contextmanager

from installed_applicant_check import CheckFailure, require
import installed_company_draft_window as draft


TITLE = 'My application history'
EMPTY = 'No current report'
REPORTED = 'Report 1 · Reported by you'
APPLY = 'I applied outside Kareero'
INTERVIEW = 'Record interview'
UNKNOWN = 'Date unknown'
SAVE = 'Save record'
PRIVACY = 'Private on this device. Recording an outcome sends nothing to the company.'
EVENTS = ('Application · Date unknown', 'Interview · Date unknown')
CHECKBOX = ('check box',)
ORIGINAL_EMPTY = 'original-draft-empty'
REPORT_COMPANY = 'report-company-opened'
WRITE_STEPS = (REPORT_COMPANY, 'newer-draft-empty', ORIGINAL_EMPTY,
               'application-reviewed', 'application-recorded', 'interview-reviewed', 'interview-recorded',
               'reported-draft-restored')
READ_STEPS = ('original-report-reopened', 'newer-draft-still-empty')
ORIGINAL_OPEN_REFUSALS = frozenset('application-history-' + ORIGINAL_EMPTY + '-' + edge
                                   for edge in ('bind', 'focus', 'activate', 'read', 'read-acquisition',
                                                'read-panel', 'read-revision', 'read-report', 'read-focus',
                                                'read-visibility', 'read-stability'))
COMPANY_OPEN_EDGES = (
    'document', 'open-goal', 'goal-heading', 'followed-companies-focus', 'followed-companies-activate',
    'namesakes', 'original-select', 'company-source', 'private-reason', 'saved-drafts-focus', 'saved-drafts-activate',
)
COMPANY_OPEN_REFUSALS = frozenset('application-history-' + REPORT_COMPANY + '-' + edge
                                  for edge in COMPANY_OPEN_EDGES)
REASONS = ({'application-history-' + step for step in WRITE_STEPS + READ_STEPS}
           | ORIGINAL_OPEN_REFUSALS | COMPANY_OPEN_REFUSALS)


@contextmanager
def stage(step, observe):
    try:
        yield
    except CheckFailure as failed:
        if (step == ORIGINAL_EMPTY and failed.reason in ORIGINAL_OPEN_REFUSALS
                or step == REPORT_COMPANY and failed.reason in COMPANY_OPEN_REFUSALS):
            raise
        raise CheckFailure('application-history-' + step) from None
    observe(step)


@contextmanager
def original_open_boundary(enabled, edge):
    try:
        yield
    except CheckFailure as failed:
        if enabled:
            if failed.reason in ORIGINAL_OPEN_REFUSALS:
                raise
            raise CheckFailure('application-history-' + ORIGINAL_EMPTY + '-' + edge) from None
        raise


def check(condition):
    require(condition, 'fixture-verify')


def one(rows):
    matches = list(rows)
    check(len(matches) == 1)
    return matches[0]


def visible(rows, roles):
    return [row for row in rows if row['role'] in roles and 'VISIBLE' in row['states']]


def control(rows, name, roles=draft.BUTTONS):
    target = one(row for row in visible(rows, roles) if row['name'] == name)
    check(draft.ENABLED <= target['states'] and target['identity'] is not None)
    return target


def binding(row):
    check(row['identity'] is not None and row['path'])
    return row['identity'], row['path']


def opener(revision):
    return f'My application history for revision {revision}'


def original_item(tree, company, documents, revision):
    check(draft.history_matches(tree, documents, company))
    branch = draft.scope(tree, (company, 'Saved drafts'), 'history')
    check(not draft.has_private_material(branch))
    items = visible(branch, ('list item',))
    check(len(items) == 2)
    targets = {}
    for item, number in zip(items, (2, 1), strict=True):
        target = control(branch, opener(number))
        check(draft.inside(target, item['path']) and target['identity'] != item['identity'])
        targets[number] = binding(item), binding(target)
    check(targets[1][1][0] != targets[2][1][0])
    return targets[revision]


def check_screen(branch, company, document, revision):
    revisions = {value for row in branch if 'VISIBLE' in row['states']
                 for value in draft.values(row) if value.startswith('Revision ')}
    check(draft.present(branch, f'{draft.GOAL} · {company}')
          and revisions == {f"Revision {revision} · {document['filename']}"}
          and not draft.has_private_material(branch))


def event_rows(branch, count):
    check(count in (0, 1, 2) and draft.present(branch, PRIVACY))
    items = visible(branch, ('list item',))
    check(len(items) == count)
    if not count:
        check(draft.present(branch, EMPTY) and not draft.present(branch, REPORTED))
        control(branch, APPLY)
    else:
        check(draft.present(branch, REPORTED) and not draft.present(branch, EMPTY)
              and not draft.present(branch, APPLY))
        parent = one(row for row in visible(branch, ('list',)) if row['path'] == items[0]['path'][:-1])
        for item, value in zip(items, EVENTS[:count], strict=True):
            check(item['path'][:-1] == parent['path'])
            local = [row for row in branch if draft.inside(row, item['path'])]
            check(draft.present(local, value))
            check(not any(draft.present(local, other) for other in EVENTS if other != value))
            check(not draft.present([row for row in branch if not draft.inside(row, item['path'])], value))
        if count == 1:
            control(branch, INTERVIEW)
        else:
            check(not draft.present(branch, INTERVIEW))
    check(not any(draft.present(branch, line) for line in EVENTS[count:]))


def review(branch, action):
    check(all(draft.present(branch, line) for line in (
        action + ' · Report 1', 'Original destination · ' + draft.DESTINATION,
        'Event date · ' + UNKNOWN, 'Saving adds your account to this draft on this device. Nothing is sent.',
        'Older versions of Kareero may be unable to open the updated company records.',
    )))
    control(branch, SAVE)


def focus_guard(app, heading, label, roles, inspect):
    """Acquire one verified target by Tab, then confirm the same foreground object."""
    original, _ = draft.focus(app, heading, label, roles, inspect_tree=inspect)
    tree = draft.snapshot(app)
    inspect(tree)
    target = control(draft.scope(tree, heading, 'history'), label, roles)
    check(binding(target) == binding(original) and 'FOCUSABLE' in target['states'])
    draft.require_note_focus(tree, target)
    app.visible(target)
    draft.keyboard(app)
    return target


class Report:
    def __init__(self, app, company, documents, revision):
        self.app = app
        self.company = company
        self.documents = documents
        self.revision = revision
        self.saved = (company, 'Saved drafts')
        self.panel = (company, TITLE)
        self.owner = None
        self.original_read_diagnostic = False

    def open(self, count, *, diagnose_original=False):
        diagnostic = diagnose_original and self.revision == 1 and count == 0

        def available(tree):
            return original_item(tree, self.company, self.documents, self.revision) if draft.present(
                tree, draft.INTRODUCTIONS[0]) and draft.present(tree, draft.INTRODUCTIONS[1]) else None

        with original_open_boundary(diagnostic, 'bind'):
            self.link = draft.wait(self.app, available, 'history')

        def bound(tree):
            check(available(tree) == self.link)

        with original_open_boundary(diagnostic, 'focus'):
            focus_guard(self.app, self.saved, opener(self.revision), draft.BUTTONS, bound)
        with original_open_boundary(diagnostic, 'activate'):
            self.app.key('Return')
        self.original_read_diagnostic = diagnostic
        try:
            with original_open_boundary(diagnostic, 'read'):
                self.confirm(count)
        finally:
            self.original_read_diagnostic = False

    def verify(self, tree, title, prove):
        with original_open_boundary(self.original_read_diagnostic, 'read-panel'):
            panel = draft.scope(tree, self.panel, 'history')
            region = draft.named_region(panel, TITLE, 'history')
            anchor = one(row for row in visible(panel, ('heading',)) if TITLE in draft.values(row))
            owner = binding(region), binding(anchor)
            check(self.owner is None or self.owner == owner)
        with original_open_boundary(self.original_read_diagnostic, 'read-revision'):
            check_screen(panel, self.company, self.documents[self.revision - 1], self.revision)
        with original_open_boundary(self.original_read_diagnostic, 'read-report'):
            active = one(row for row in visible(panel, ('heading',)) if title in draft.values(row))
            prove(panel)
        self.owner = owner
        return active

    def see(self, title, prove):
        def ready(tree):
            if not any(title in draft.values(row) for row in visible(tree, ('heading',))):
                return None
            active = self.verify(tree, title, prove)
            with original_open_boundary(self.original_read_diagnostic, 'read-focus'):
                draft.require_note_focus(tree, active)
            with original_open_boundary(self.original_read_diagnostic, 'read-visibility'):
                self.app.visible(active)
            with original_open_boundary(self.original_read_diagnostic, 'read'):
                draft.keyboard(self.app)
            return binding(active)

        with original_open_boundary(self.original_read_diagnostic, 'read-acquisition'):
            first = draft.wait(self.app, ready, 'history')
        with original_open_boundary(self.original_read_diagnostic, 'read-stability'):
            check(ready(draft.snapshot(self.app)) == first)

    def confirm(self, count):
        self.see(REPORTED if count else EMPTY, lambda branch: event_rows(branch, count))

    def activate(self, title, prove, label, roles=draft.BUTTONS):
        def inspect(tree):
            self.verify(tree, title, prove)

        target = focus_guard(self.app, self.panel, label, roles, inspect)
        self.app.key('space' if roles == CHECKBOX else 'Return')
        return binding(target)

    def prepare(self, action, previous):
        self.activate(REPORTED if previous else EMPTY, lambda rows: event_rows(rows, previous), action)

        def unchecked(rows):
            check('CHECKED' not in control(rows, UNKNOWN, CHECKBOX)['states'])

        self.see(action, unchecked)
        toggle = self.activate(action, unchecked, UNKNOWN, CHECKBOX)

        def toggled(tree):
            self.verify(tree, action, lambda rows: None)
            target = control(draft.scope(tree, self.panel, 'history'), UNKNOWN, CHECKBOX)
            check(binding(target) == toggle)
            draft.require_note_focus(tree, target)
            return True if 'CHECKED' in target['states'] else None

        draft.wait(self.app, toggled, 'history')

        def checked(rows):
            target = control(rows, UNKNOWN, CHECKBOX)
            check(binding(target) == toggle and 'CHECKED' in target['states'])

        self.activate(action, checked, 'Review')
        self.see('Review your record', lambda rows: review(rows, action))

    def save(self, action, count):
        self.activate('Review your record', lambda rows: review(rows, action), SAVE)
        self.confirm(count)

    def back(self, count):
        self.activate(REPORTED if count else EMPTY, lambda rows: event_rows(rows, count), 'Back to saved drafts')

        def returned(tree):
            if not draft.present(tree, draft.INTRODUCTIONS[0]):
                return None
            check(original_item(tree, self.company, self.documents, self.revision) == self.link)
            link = control(draft.scope(tree, self.saved, 'history'), opener(self.revision))
            draft.require_note_focus(tree, link)
            self.app.visible(link)
            draft.keyboard(self.app)
            return True

        draft.wait(self.app, returned, 'history')


def open_report_company(app):
    edge = 'document'

    def mark(next_edge):
        nonlocal edge
        if next_edge not in COMPANY_OPEN_EDGES:
            raise CheckFailure('application-history-' + REPORT_COMPANY)
        edge = next_edge

    try:
        company = draft.open_goal(app, visit='reader', mark=mark)
        mark('private-reason')
        draft.evidence(app, company, 'company', draft.REASON, visit='reader', surface='private-reason')
        mark('saved-drafts-focus')
        draft.press(app, company, 'Saved drafts', before_return=lambda: mark('saved-drafts-activate'))
    except CheckFailure:
        raise CheckFailure('application-history-' + REPORT_COMPANY + '-' + edge) from None
    return company


def write_history(app, documents, observe):
    with stage(REPORT_COMPANY, observe):
        draft.validate_documents(documents)
        company = open_report_company(app)
    with draft.exact_inventory(app):
        with stage(WRITE_STEPS[1], observe):
            newer = Report(app, company, documents, 2)
            newer.open(0)
            newer.back(0)
        with stage(WRITE_STEPS[2], observe):
            original = Report(app, company, documents, 1)
            original.open(0, diagnose_original=True)
        with stage(WRITE_STEPS[3], observe):
            original.prepare(APPLY, 0)
        with stage(WRITE_STEPS[4], observe):
            original.save(APPLY, 1)
        with stage(WRITE_STEPS[5], observe):
            original.prepare(INTERVIEW, 1)
        with stage(WRITE_STEPS[6], observe):
            original.save(INTERVIEW, 2)
        with stage(WRITE_STEPS[7], observe):
            original.back(2)


def read_history(app, company, documents, observe):
    with draft.exact_inventory(app):
        for step, revision, count in zip(READ_STEPS, (1, 2), (2, 0), strict=True):
            with stage(step, observe):
                report = Report(app, company, documents, revision)
                report.open(count)
                report.back(count)
