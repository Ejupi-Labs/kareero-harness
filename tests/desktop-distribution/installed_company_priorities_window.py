"""Read and compare saved priorities through the installed company's keyboard route."""

from contextlib import contextmanager
import re
import time

from installed_applicant_check import CheckFailure, require
import installed_company_draft_window as draft


PRIORITIES = 'Priorities for this goal'
CURRENT = 'Current priorities and evidence'
REVIEW = 'Review priority changes'
COMPARE = 'Compare followed companies'
GENERAL = 'Publishes company information'
TEAM = 'Predictable shifts'
TEAM_LABEL = 'Platform (team)'
ORIGINAL_URL = 'https://alder.example/works'
PEER_URL = 'https://other-alder.example/works'
ORIGINAL_DATE = '2023-11-14'
OFFICIAL_QUOTE = 'Alder Works company information'
PEER_REASON = 'I want to learn about the other workshop.'
COMPONENTS = ('Favorable', 'Contrary', 'Conflicting', 'Unknown')
WEIGHTS = ('1 · Useful', '2 · Important', '3 · Essential to investigate')
CURRENT_SCOPE = ('All priorities', 'General', TEAM_LABEL)
SOURCE_CHOICES = ('Choose evidence source', 'Personal quotation', 'Saved official observation')
DIRECTIONS = ('Choose direction', 'Supports this priority', 'Works against it')
EDITABLE = draft.ENTRIES
TERMS = ('description term', 'term')
DESCRIPTIONS = ('description value', 'description')
SOURCE_TEXT = ('blockquote', 'paragraph', 'text', 'static', 'section-text', 'label')
WINDOW_FOCUS = {'FOCUSED', 'FOCUSABLE'}

WRITE_STEPS = (
    'priority-company-verified', 'priority-criteria-reviewed', 'priority-criteria-saved',
    'priority-official-evidence-reviewed', 'priority-assessment-saved', 'priority-scope-verified',
    'priority-namesake-unassessed', 'priority-source-returned',
)
READ_STEPS = (
    'priority-namesake-reopened', 'priority-original-reopened', 'priority-assessment-reopened',
    'priority-evidence-reopened', 'priority-passive-returned',
)
CONTROL = 'company-priorities-priority-company-verified'
FIRST_COMPARISON_REFUSALS = frozenset(CONTROL + '-' + detail for detail in (
    'fresh-read', 'fresh-arrival', 'company-recheck', 'saved-reason', 'source-status',
    'source-quote', 'source-address', 'opener-binding', 'opener-focus', 'comparison-arrival',
    'comparison-owner', 'comparison-focus', 'empty-wording', 'empty-assessment',
    'empty-favorable', 'empty-contrary', 'empty-conflicting', 'empty-unknown',
))
CRITERIA_CONTROL = 'company-priorities-' + WRITE_STEPS[1]
REVIEW_PROPOSAL_FAILURES = (
    'summary-group', 'summary-items', 'summary-wording', 'assessment-group',
    'question-items', 'question-wording', 'question-scope',
)
FIRST_CRITERIA_REFUSALS = frozenset(CRITERIA_CONTROL + '-' + detail for detail in (
    'set', 'first-wording', 'first-weight', 'add', 'second-wording', 'second-scope',
    'team-name', 'second-weight', 'submit', 'review-arrival',
    *('first-wording-' + reason for reason in (
        'old-view', 'editor', 'target', 'focus', 'editable', 'value', 'input', 'readback',
    )),
    *('review-' + reason for reason in (
        'acquisition', 'owner', 'ready-state', 'first-save-notice', 'scope-warning', 'questions', 'totals', 'comparison', *REVIEW_PROPOSAL_FAILURES,
    )),
))
REASONS = (frozenset('company-priorities-' + step for step in (*WRITE_STEPS, *READ_STEPS))
           | FIRST_COMPARISON_REFUSALS | FIRST_CRITERIA_REFUSALS)


class FirstComparisonRefusal(CheckFailure):
    def __init__(self, detail):
        reason = CONTROL + '-' + detail
        super().__init__(reason if reason in FIRST_COMPARISON_REFUSALS else CONTROL)


@contextmanager
def first_check(detail, enabled=True):
    try:
        yield
    except FirstComparisonRefusal:
        raise
    except CheckFailure:
        if enabled:
            raise FirstComparisonRefusal(detail) from None
        raise


def first_observation(app, inspect, fallback):
    latest = fallback
    timeout = 'priorities-observation-deadline'

    def read(tree):
        nonlocal latest
        value, detail = inspect(tree)
        latest = detail or fallback
        return value

    try:
        return draft.wait(app, read, timeout)
    except FirstComparisonRefusal:
        raise
    except CheckFailure as failed:
        # A failed native read has no completed new frame to classify.
        raise FirstComparisonRefusal(latest if failed.reason == 'company-draft-' + timeout else fallback) from None


class FirstCriteriaRefusal(CheckFailure):
    def __init__(self, detail):
        reason = CRITERIA_CONTROL + '-' + detail
        super().__init__(reason if reason in FIRST_CRITERIA_REFUSALS else CRITERIA_CONTROL)


@contextmanager
def criteria_check(detail):
    try:
        yield
    except FirstCriteriaRefusal:
        raise
    except CheckFailure:
        raise FirstCriteriaRefusal(detail) from None


@contextmanager
def stage(step, observe):
    reason = 'company-priorities-' + step
    try:
        yield
    except CheckFailure as failed:
        if (step == WRITE_STEPS[0] and isinstance(failed, FirstComparisonRefusal)
                or step == WRITE_STEPS[1] and isinstance(failed, FirstCriteriaRefusal)):
            raise
        raise CheckFailure(reason) from None
    observe(step)


def _one(items):
    found = list(items)
    require(len(found) == 1, CONTROL)
    return found[0]


def _binding(row):
    require(row.get('identity') is not None and type(row.get('path')) is tuple and row['path'], CONTROL)
    return row['path'], row['identity']


def _visible(tree):
    return [row for row in tree if 'VISIBLE' in row['states']]


def _heading(tree, title):
    return _one(row for row in _visible(tree) if row['role'] == 'heading' and title in draft.values(row))


def _branch(tree, heading):
    anchor = _heading(tree, heading)
    parent = _one(row for row in tree if row['path'] == anchor['path'][:-1])
    require(_binding(parent) and 'VISIBLE' in parent['states'], CONTROL)
    return [row for row in tree if draft.inside(row, parent['path'])]


def _labeled_values(tree, label):
    values = []
    terms = [row for row in _visible(tree) if row['role'] in TERMS and label in draft.values(row)]
    for term in terms:
        path = (*term['path'][:-1], term['path'][-1] + 1)
        fields = [row for row in _visible(tree) if row['path'] == path and row['role'] in DESCRIPTIONS]
        if len(fields) != 1:
            return []
        values.append(draft.values(fields[0]))
    return values


def _pairs(tree, expected):
    return all(_labeled_values(tree, label) == [{value}] for label, value in expected)


def _exact(tree, value, roles=None):
    return [row for row in _visible(tree) if (roles is None or row['role'] in roles)
            and value in draft.values(row)]


def official_passage(tree, *, count=1, raw=None):
    exact = _exact(tree, OFFICIAL_QUOTE, SOURCE_TEXT)
    matches = [
        row for row in exact if not any(other is not row and draft.inside(other, row["path"]) for other in exact)
    ]
    if len(matches) != count or _exact(tree, draft.INSTRUCTIONS) or raw and any(raw(row) != OFFICIAL_QUOTE for row in matches):
        return False

    def owned(quote):
        # The paragraph may be exposed inside a blockquote. Bind its sibling
        # description list before accepting any of the provenance values.
        for depth in (1, 2):
            container = quote['path'][:-depth]
            if not container:
                continue
            passage = [row for row in tree if draft.inside(row, container)]
            labels = (
                ('Attribution', 'Saved official observation'), ('Source description', draft.COMPANY),
                ('Source type', 'Official company evidence'),
                ('Citation', ORIGINAL_URL), ('Consulted on', ORIGINAL_DATE),
                ('Published on', 'Publication date unavailable'), ('Scope', 'General'),
            )
            terms = [row for row in _visible(passage) if row['role'] in TERMS and
                     draft.values(row) & {label for label, _ in labels}]
            if (len(terms) == len(labels) and len({row['path'][:-1] for row in terms}) == 1
                    and _pairs(passage, labels)):
                return terms[0]['path'][:-1]
        return None

    blocks = [owned(quote) for quote in matches]
    return None not in blocks and len(set(blocks)) == count


def comparison_rows(tree, *, original_assessed=True):
    items = [row for row in _visible(tree) if row['role'] == 'list item']
    if len(items) != 2 or any(draft.inside(row, other['path']) for row in items for other in items if row is not other):
        return False
    original = 'Attention balance +3' if original_assessed else 'Unassessed'
    ballots = ((ORIGINAL_URL, original), (PEER_URL, 'Unassessed'))
    for url, rating in ballots:
        matches = [[row for row in tree if draft.inside(row, item['path'])] for item in items]
        owned = [branch for branch in matches if len(_exact(branch, url, SOURCE_TEXT)) == 1]
        if len(owned) != 1:
            return False
        branch = owned[0]
        balances = [row for row in _visible(branch) if row['role'] in SOURCE_TEXT and any(
            value == 'Unassessed' or value.startswith('Attention balance ') for value in draft.values(row))]
        if (len(balances) != 1 or draft.values(balances[0]) != {rating}
                or len(_exact(branch, draft.COMPANY + ' · /works')) != 1
                or any(_exact(branch, other_url) for other_url, _ in ballots if other_url != url)):
            return False
    return True


def selection_inventory(tree, menu, labels, expected):
    choices = [row for row in tree if draft.inside(row, menu['path']) and row['role'] in draft.OPTIONS]
    require(tuple(row['name'] for row in choices) == labels and len(set(labels)) == len(labels) and expected in labels,
            CONTROL)
    require([row['name'] for row in choices if 'SELECTED' in row['states']] == [expected]
            and menu['selected'] == {expected} and all('VISIBLE' in row['states'] for row in choices), CONTROL)
    witnesses = tuple((*_binding(row), row['name']) for row in choices)
    require(len({record[0] for record in witnesses}) == len(witnesses), CONTROL)
    return witnesses


def _parent_review_status(panel, tree):
    return [row for row in _visible(tree) if row['role'] in draft.NOTE_STATUSES
            and row['path'][:-1] == panel['path']]


def review_pending(panel, tree, proposal):
    parent_status = _parent_review_status(panel, tree)
    if len(parent_status) != 1 or parent_status[0] in proposal:
        return False
    owner = parent_status[0]
    values = draft.values(owner)
    children = [row for row in _visible(tree) if row['path'][:-1] == owner['path']
                and row['role'] in SOURCE_TEXT and draft.values(row)]
    if len(children) > 1:
        return False
    if children:
        values |= draft.values(children[0])
    ready = 'The reviewed change is ready.'
    return (values == {ready} and not any(
        ready in draft.values(row) and row is not owner and not any(row is child for child in children)
        for row in _visible(tree) if row['role'] in draft.NOTE_STATUSES + SOURCE_TEXT)
        and not _exact(tree, 'Change saved.', draft.NOTE_STATUSES))


class KeyboardJourney:
    def __init__(self, app, domain=draft.ORIGINAL):
        self.app = app
        self.domain = domain
        self.anchor = None
        self.review_status = None
        self.first_review = None

    def guard(self, tree):
        region = draft.named_region(tree, PRIORITIES, 'company')
        branch = [row for row in tree if draft.inside(row, region['path'])]
        original = _binding(region), _binding(_heading(branch, PRIORITIES))
        require(self.anchor is None or original == self.anchor, CONTROL)
        expected = draft.company_heading(self.domain)
        url = ORIGINAL_URL if self.domain == draft.ORIGINAL else PEER_URL
        other = draft.PEER if self.domain == draft.ORIGINAL else draft.ORIGINAL
        saved_details = [row for row in _visible(branch) if row['role'] in SOURCE_TEXT and any(
            re.search(r'(?:^| · )Saved on this device · .+ UTC$', value) for value in draft.values(row))]
        require(all(draft.present(branch, value) for value in (draft.GOAL, expected, url)) and len(saved_details) == 1
                and not draft.present(branch, draft.company_heading(other))
                and not draft.has_private_material(branch) and not draft.present(branch, PEER_REASON), CONTROL)
        return region, branch

    def acquire(self, label, roles=draft.BUTTONS, *, section=None):
        def read(tree):
            panel, branch = self.guard(tree)
            if section:
                local = _branch(branch, section)
                target = _one(row for row in _visible(local) if row['role'] in roles and row['name'] == label)
                if section == REVIEW and self.first_review is not None:
                    owner, title, local = review_branch(tree, branch)
                    issue, proposed = first_review_projection(local, self.domain)
                    require(issue is None and target in local
                            and (_binding(owner), _binding(title), (*_binding(target), target['role']), proposed)
                            == self.first_review and review_pending(panel, branch, local)
                            and self.review_status == _binding(_parent_review_status(panel, branch)[0]), CONTROL)

        target, _ = draft.focus(self.app, PRIORITIES, label, roles, inspect_tree=read)
        return target

    def focused(self, tree, original, label, roles, section=None):
        _, branch = self.guard(tree)
        if section:
            branch = _branch(branch, section)
        target = _one(row for row in _visible(branch) if row['role'] in roles and row['name'] == label)
        require(_binding(target) == _binding(original) and draft.ENABLED | WINDOW_FOCUS <= target['states'], CONTROL)
        draft.require_note_focus(tree, target)
        self.app.visible(target)
        draft.keyboard(self.app)
        return target

    def press(self, label, *, section=None, prove=None):
        original = self.acquire(label, section=section)
        tree = draft.snapshot(self.app)
        self.focused(tree, original, label, draft.BUTTONS, section)
        if prove or section == REVIEW:
            panel, branch = self.guard(tree)
            proposal = _branch(branch, section) if section else branch
            if section == REVIEW:
                require(review_pending(panel, branch, proposal)
                        and self.review_status == _binding(_parent_review_status(panel, branch)[0]), CONTROL)
            if section == REVIEW and self.first_review is not None:
                owner, title, proposal = review_branch(tree, branch)
                save = _one(_exact(branch, 'Save reviewed change', draft.BUTTONS))
                binding = (*_binding(save), save['role'])
                require(save in proposal and (_binding(owner), _binding(title), binding) == self.first_review[:3]
                        and (*_binding(original), original['role']) == binding, CONTROL)
                issue, proposed = first_review_projection(proposal, self.domain)
                require(issue is None and proposed == self.first_review[3], CONTROL)
            if prove:
                require(prove(proposal), CONTROL)
        self.app.key('Return')
        if section == REVIEW:
            self.first_review = None
        return original

    def fill_first_wording(self, opener, text):
        import installed_applicant_window as desktop

        editor = 'Set priorities'
        label = 'Priority 1 wording'
        editor_binding = None
        pending = 'old-view'

        def inspect(tree):
            nonlocal editor_binding, pending
            with criteria_check('first-wording-editor'):
                _, branch = self.guard(tree)
                current = _exact(branch, CURRENT, ('heading',))
                headings = _exact(tree, editor, ('heading',))
                actions = _exact(branch, editor, draft.BUTTONS)
                fields = [row for row in _visible(tree) if row['role'] in EDITABLE
                          and row['name'] == label]
                require(len(current) <= 1 and len(headings) <= 1 and not (current and headings),
                        CONTROL)

            if not headings:
                with criteria_check('first-wording-old-view'):
                    require(editor_binding is None and len(current) == 1 and len(actions) == 1
                            and not fields, CONTROL)
                    old = _branch(branch, CURRENT)
                    control = actions[0]
                    require(control in old and _binding(control) == _binding(opener)
                            and control['role'] == opener['role'] and control['name'] == editor
                            and draft.ENABLED | WINDOW_FOCUS <= control['states'], CONTROL)
                    draft.require_note_focus(tree, control)
                pending = 'old-view'
                return None

            with criteria_check('first-wording-editor'):
                heading = headings[0]
                owner = _one(row for row in branch if row['path'] == heading['path'][:-1])
                require(heading in branch and draft.values(heading) == {editor}
                        and owner['role'] in ('form', 'landmark', 'section', 'panel', 'grouping')
                        and owner['name'] == editor and 'VISIBLE' in owner['states']
                        and not actions, CONTROL)
                incoming = _binding(owner), _binding(heading)
                require(editor_binding is None or incoming == editor_binding, CONTROL)
                editor_binding = incoming

            with criteria_check('first-wording-target'):
                require(len(fields) <= 1, CONTROL)
                field = fields[0] if fields else None
                if field is not None:
                    require(draft.inside(field, owner['path'])
                            and draft.ENABLED | {'FOCUSABLE'} <= field['states'], CONTROL)
                    _binding(field)
                require(not any(row is not field and ('EDITABLE' in row['states']
                                or row['role'] == 'entry'
                                or row['role'] in EDITABLE and 'FOCUSABLE' in row['states'])
                                for row in _visible(branch)), CONTROL)
            pending = 'target'
            return heading, field

        def arrival(tree):
            result = inspect(tree)
            if result is None:
                return None
            heading, target = result
            with criteria_check('first-wording-focus'):
                require('FOCUSABLE' in heading['states'], CONTROL)
                draft.require_note_focus(tree, heading)
            if target is None:
                return None
            with criteria_check('first-wording-editable'):
                require('EDITABLE' in target['states'], CONTROL)
            return heading, target

        try:
            heading, original = draft.wait(self.app, arrival, 'first-wording-arrival')
        except FirstCriteriaRefusal:
            raise
        except CheckFailure as failed:
            detail = pending if failed.reason == 'company-draft-first-wording-arrival' else 'editor'
            raise FirstCriteriaRefusal('first-wording-' + detail) from None

        def bound(tree):
            result = inspect(tree)
            with criteria_check('first-wording-target'):
                require(result is not None and result[1] is not None, CONTROL)
                owner_heading, field = result
                require(_binding(field) == _binding(original) and field['role'] == original['role'],
                        CONTROL)
            return owner_heading, field

        def prove_field(tree, field):
            draft.require_note_focus(tree, field)
            require(WINDOW_FOCUS <= field['states'], CONTROL)
            self.app.visible(field)
            draft.keyboard(self.app)

        deadline = time.monotonic() + 24
        with criteria_check('first-wording-focus'):
            self.app.visible(heading)
            draft.keyboard(self.app)
            require(time.monotonic() < deadline, CONTROL)
            self.app.key('Tab')
        for _ in range(60):
            with criteria_check('first-wording-focus'):
                require(time.monotonic() < deadline, CONTROL)
                tree = draft.snapshot(self.app)
            current_heading, field = bound(tree)
            with criteria_check('first-wording-focus'):
                require(time.monotonic() < deadline, CONTROL)
                if 'FOCUSED' in field['states']:
                    prove_field(tree, field)
                    require(time.monotonic() < deadline, CONTROL)
                    break
                # A complete projection can still report the same heading's
                # focus after Tab. Observe it passively, never send Tab again.
                draft.require_note_focus(tree, current_heading)
            time.sleep(.06)
        else:
            raise FirstCriteriaRefusal('first-wording-focus')

        with criteria_check('first-wording-editable'):
            require('EDITABLE' in field['states'], CONTROL)
        # A focus arrival is not the final pre-input check. Retain the
        # separate fresh owner and keyboard proof used by other fields.
        with criteria_check('first-wording-focus'):
            require(time.monotonic() < deadline, CONTROL)
            tree = draft.snapshot(self.app)
            _, field = bound(tree)
            prove_field(tree, field)
        with criteria_check('first-wording-editable'):
            require('EDITABLE' in field['states'], CONTROL)
        with criteria_check('first-wording-value'):
            require(draft.raw_note_value(desktop, field['identity']) == '', CONTROL)
        with criteria_check('first-wording-input'):
            require(time.monotonic() < deadline, CONTROL)
            desktop.input_command('xdotool', 'type', '--clearmodifiers', text, reason=CONTROL)

        def readback(tree):
            _, current = bound(tree)
            prove_field(tree, current)
            require('EDITABLE' in current['states'], CONTROL)
            value = draft.raw_note_value(desktop, current['identity'])
            require(isinstance(value, str) and text.startswith(value), CONTROL)
            return True if value == text else None

        try:
            draft.wait(self.app, readback, 'control')
        except CheckFailure:
            raise FirstCriteriaRefusal('first-wording-readback') from None

    def fill(self, section, label, text):
        import installed_applicant_window as desktop

        original = self.acquire(label, EDITABLE, section=section)
        field = self.focused(draft.snapshot(self.app), original, label, EDITABLE, section)
        require('EDITABLE' in field['states'] and draft.raw_note_value(desktop, field['identity']) == '', CONTROL)
        desktop.input_command('xdotool', 'type', '--clearmodifiers', text, reason=CONTROL)

        def readback(tree):
            field = self.focused(tree, original, label, EDITABLE, section)
            return True if draft.raw_note_value(desktop, field['identity']) == text else None

        draft.wait(self.app, readback, 'control')

    def choose(self, label, labels, selected, target, *, section=None):
        original = self.acquire(label, draft.SELECTS, section=section)
        tree = draft.snapshot(self.app)
        last = self.focused(tree, original, label, draft.SELECTS, section)
        choices = selection_inventory(tree, last, labels, selected)
        start, end = labels.index(selected), labels.index(target)
        direction = 1 if end > start else -1
        for position in range(start, end, direction):
            menu = self.focused(tree, original, label, draft.SELECTS, section)
            require(selection_inventory(tree, menu, labels, labels[position]) == choices, CONTROL)
            self.app.key('Down' if direction == 1 else 'Up')
            expected = labels[position + direction]

            def readback(rows):
                current = self.focused(rows, original, label, draft.SELECTS, section)
                if current['selected'] == {labels[position]}:
                    return None
                require(selection_inventory(rows, current, labels, expected) == choices, CONTROL)
                return rows

            tree = draft.wait(self.app, readback, 'choice')

    def see(self, section, predicate, *, first_fault=None, initial_review=False):
        if initial_review:
            return self.see_first_review()

        def observe(tree):
            if not _exact(tree, PRIORITIES, ('heading',)):
                return None, 'comparison-arrival'
            with first_check('comparison-owner', first_fault is not None):
                panel, branch = self.guard(tree)
                local = branch
                if section:
                    if not _exact(branch, section, ('heading',)):
                        return None, 'empty-assessment'
                    local = _branch(branch, section)
            if section == REVIEW:
                require(review_pending(panel, branch, local), CONTROL)
                status = _binding(_parent_review_status(panel, branch)[0])
                require(self.review_status is None or self.review_status == status, CONTROL)
                self.review_status = status
            if first_fault is not None:
                issue = first_fault(local)
                return (local if issue is None else None), issue
            return (local if predicate(local) else None), None

        if first_fault is not None:
            return first_observation(self.app, observe, 'empty-assessment')
        return draft.wait(self.app, lambda tree: observe(tree)[0], 'control')

    def see_first_review(self):
        def observe(tree):
            with criteria_check('review-owner'):
                panel, branch = self.guard(tree)
            if not _exact(tree, REVIEW, ('heading',)) and not _exact(tree, REVIEW, REVIEW_ROLES):
                return None
            with criteria_check('review-owner'):
                owner, title, proposal = review_branch(tree, branch)
                self.app.visible(title)
            with criteria_check('review-ready-state'):
                save = _one(_exact(branch, 'Save reviewed change', draft.BUTTONS))
                require(save in proposal and draft.ENABLED <= save['states'] and _binding(save)
                        and review_pending(panel, branch, proposal), CONTROL)
                status = _binding(_parent_review_status(panel, branch)[0])
                require(self.review_status is None or self.review_status == status, CONTROL)
            issue, proposed = first_review_projection(proposal, self.domain)
            if issue is not None:
                raise FirstCriteriaRefusal(issue)
            self.review_status = status
            self.first_review = _binding(owner), _binding(title), (*_binding(save), save['role']), proposed
            return proposal

        with criteria_check('review-acquisition'):
            return draft.wait(self.app, observe, 'control')


def company_ready(app, domain, *, fresh=False, first=False):
    company = draft.company_heading(domain)
    expected = ((draft.REASON, draft.ORIGINAL_SOURCE_CONFIRMED, OFFICIAL_QUOTE, ORIGINAL_URL)
                if domain == draft.ORIGINAL else (PEER_REASON, 'Application channel unknown', PEER_URL))
    if fresh:
        peer = draft.company_heading(draft.PEER if domain == draft.ORIGINAL else draft.ORIGINAL)
        with first_check('fresh-arrival', first):
            draft.refresh_company_after_draft(app, company, arrival_visit='writer', excluded_company=peer,
                                             before_return=lambda: first_check('fresh-read', first))
    if first:
        def inspect(tree):
            if not _exact(tree, company, ('heading',)):
                return None, 'company-recheck'
            with first_check('company-recheck'):
                branch = draft.scope(tree, company, 'company')
            for value, detail in zip(expected, ('saved-reason', 'source-status', 'source-quote', 'source-address'),
                                     strict=True):
                if not draft.present(branch, value):
                    return None, detail
            return branch, None

        branch = first_observation(app, inspect, 'company-recheck')
    else:
        branch = draft.evidence(app, company, 'company', *expected)
    with first_check('company-recheck', first):
        require(not draft.present(branch, draft.company_heading(draft.PEER if domain == draft.ORIGINAL else draft.ORIGINAL)),
                CONTROL)
    return company


def enter(app, domain, *, first=False):
    company = company_ready(app, domain, first=first)
    try:
        opener, _ = draft.focus(app, company, PRIORITIES)
    except CheckFailure as failed:
        if first:
            raise FirstComparisonRefusal('opener-binding' if failed.reason == 'company-draft-control'
                                         else 'opener-focus') from None
        raise
    with first_check('opener-binding', first):
        tree = draft.snapshot(app)
        target = draft.scoped_control(tree, company, PRIORITIES)
        require(_binding(target) == _binding(opener), CONTROL)
    with first_check('opener-focus', first):
        draft.require_note_focus(tree, target)
        app.visible(target)
        draft.keyboard(app)
        app.key('Return')
    # The comparison deliberately replaces the visible company pane. Its
    # own named region and owner guard now replace the old draft-tree guard.
    app._word_draft_company = None
    journey = KeyboardJourney(app, domain)

    def opened(tree):
        if not _exact(tree, PRIORITIES, ('heading',)):
            return None, 'comparison-arrival'
        with first_check('comparison-owner', first):
            region, branch = journey.guard(tree)
            heading = _heading(branch, PRIORITIES)
        with first_check('comparison-focus', first):
            draft.require_note_focus(tree, heading)
            app.visible(heading)
        journey.anchor = _binding(region), _binding(heading)
        return True, None

    if first:
        first_observation(app, opened, 'comparison-arrival')
    else:
        draft.wait(app, lambda tree: opened(tree)[0], 'control')
    return journey, opener


def assessment_fault(tree, points, *, attention=None):
    terms = [row for row in _visible(tree) if row['role'] in TERMS and draft.values(row) & set(COMPONENTS)]
    if len(terms) != len(COMPONENTS) or len({row['path'][:-1] for row in terms}) != 1:
        return 'empty-assessment'
    list_path = terms[0]['path'][:-1]
    if not list_path or len([row for row in _visible(tree) if row['path'] == list_path
                             and row['role'] in ('description list', 'list')]) != 1:
        return 'empty-assessment'
    pairs = [row for row in tree if draft.inside(row, list_path)]
    siblings = [row for row in _visible(tree) if row['path'][:-1] == list_path[:-1] and row['role'] in SOURCE_TEXT]
    balances = [row for row in siblings if any(value == 'Unassessed' or value.startswith('Attention balance ')
                                             for value in draft.values(row))]
    for label, point in zip(COMPONENTS, points, strict=True):
        if _labeled_values(pairs, label) != [{str(point)}]:
            return 'empty-' + label.lower()
    if (len(balances) != 1 or draft.values(balances[0]) != {attention or 'Unassessed'}
            or balances[0]['path'][-1] >= list_path[-1]):
        return 'empty-assessment'
    return None


def assessment(tree, points, *, attention=None):
    return assessment_fault(tree, points, attention=attention) is None


def question(tree, criterion, group, weight, *, unanswered=True):
    items = [row for row in _visible(tree) if row['role'] == 'list item']
    branches = [[row for row in tree if draft.inside(row, item['path'])] for item in items]
    matches = [branch for branch in branches if len(_exact(branch, criterion, ('heading',))) == 1]
    if len(matches) != 1:
        return False
    result = matches[0]
    state = 'Unknown' if unanswered else 'Favorable'
    return (len(_exact(result, f'{group} · {weight} · {state}', SOURCE_TEXT)) == 1
            and bool(_exact(result, f'Question: What do we know about {criterion}?', SOURCE_TEXT)) == unanswered)


def unanswered(tree):
    return (assessment(tree, (0, 0, 0, 5))
            and question(tree, GENERAL, 'General', 'Essential to investigate')
            and question(tree, TEAM, TEAM_LABEL, 'Important'))


def supported(tree):
    return (assessment(tree, (3, 0, 0, 2), attention='Attention balance +3')
            and question(tree, GENERAL, 'General', 'Essential to investigate', unanswered=False)
            and question(tree, TEAM, TEAM_LABEL, 'Important'))


def literal_passage(tree, *, count=1):
    import installed_applicant_window as desktop

    def read(row):
        node = row['identity']
        text = draft.raw_note_value(desktop, node)
        if text is not None:
            return text
        try:
            return node.name
        except desktop.ACCESS_ERRORS:
            return None

    return official_passage(tree, count=count, raw=read)


def official_judgment(tree):
    return any(len(_exact(branch, GENERAL, ('heading',))) == 1
               and len(_exact(branch, 'Supports this priority · Active', SOURCE_TEXT)) == 1
               and literal_passage(branch)
               for item in _visible(tree) if item['role'] == 'list item'
               for branch in ([row for row in tree if draft.inside(row, item['path'])],))


def editor_fields(tree, *, evidence=False):
    import installed_applicant_window as desktop

    def field(name, roles):
        target = _one(row for row in _visible(tree) if row['role'] in roles and row['name'] == name)
        require(draft.ENABLED <= target['states'] and _binding(target), CONTROL)
        return target

    def choice(name, options, expected):
        selection_inventory(tree, field(name, draft.SELECTS), options, expected)

    if evidence:
        choice('Criterion', ('Choose criterion', f'{GENERAL} · General', f'{TEAM} · {TEAM_LABEL}'), f'{GENERAL} · General')
        choice('Direction', DIRECTIONS, DIRECTIONS[1])
        choice('Evidence source', SOURCE_CHOICES, SOURCE_CHOICES[2])
        return literal_passage(tree)
    for name, value in (('Priority 1 wording', GENERAL), ('Priority 2 wording', TEAM), ('Team name 2', 'Platform')):
        row = field(name, EDITABLE)
        require('EDITABLE' in row['states'] and draft.raw_note_value(desktop, row['identity']) == value, CONTROL)
    choice('Scope 1', ('General', 'Named team'), 'General')
    choice('Scope 2', ('General', 'Named team'), 'Named team')
    choice('Importance 1', WEIGHTS, WEIGHTS[2])
    choice('Importance 2', WEIGHTS, WEIGHTS[1])
    return True


REVIEW_ROLES = (*draft.NAMED_REGIONS, 'panel')


def review_branch(tree, branch):
    heading = _one(_exact(tree, REVIEW, ('heading',)))
    owner = _one(row for row in _visible(tree) if row['role'] in REVIEW_ROLES and row['name'] == REVIEW)
    require(owner in branch and heading in branch and heading['path'][:-1] == owner['path']
            and draft.values(heading) == {REVIEW} and _binding(owner) and _binding(heading), CONTROL)
    return owner, heading, [row for row in branch if draft.inside(row, owner['path'])]


def comparison_preview(rows):
    headings = _exact(rows, 'Unassessed companies', ('heading',))
    if len(headings) != 1:
        return False
    heading = headings[0]
    comparison = [row for row in rows if draft.inside(row, heading['path'][:-1])]
    lists = [row for row in _visible(comparison) if row['role'] == 'list'
             and row['path'][:-1] == heading['path'][:-1] and row['path'][-1] == heading['path'][-1] + 1]
    if len(lists) != 1 or len(_exact(comparison, '2 followed companies · 0 of 2 assessed', SOURCE_TEXT)) != 1:
        return False
    members = [row for row in comparison if draft.inside(row, lists[0]['path'])]
    items = sorted((row for row in _visible(members) if row['role'] == 'list item'), key=lambda row: row['path'])
    return (len(items) == 2 and comparison_rows(members, original_assessed=False)
            and all(len(_exact([row for row in members if draft.inside(row, item['path'])], url, SOURCE_TEXT)) == 1
                    for item, url in zip(items, (ORIGINAL_URL, PEER_URL), strict=True)))


FIRST_SAVE_NOTICE = 'Earlier builds cannot open this company shelf after the first save.'
SCOPE_WARNING = 'These changes affect all followed companies in this goal.'


def text_carriers(rows, literal):
    # WebKit can expose a paragraph and its only static text as the same
    # literal. A second sibling text or another paragraph remains ambiguous.
    visible = _visible(rows)
    matches = []
    for row in _exact(visible, literal, SOURCE_TEXT):
        if draft.values(row) != {literal}:
            return []
        parent = next((item for item in visible if item['path'] == row['path'][:-1]
                       and item['role'] == 'paragraph'), None)
        leaf_roles = ('text', 'static', 'section-text')
        if parent is not None and row['role'] in leaf_roles:
            row = parent
        children = [item for item in visible if item is not row and draft.inside(item, row['path'])
                    and item['role'] in SOURCE_TEXT and draft.values(item)]
        if (draft.values(row) - {literal} or len(children) > 1
                or any(row['role'] != 'paragraph' or child['path'][:-1] != row['path']
                       or child['role'] not in leaf_roles or draft.values(child) != {literal} for child in children)):
            return []
        if not any(item is row for item in matches):
            matches.append(row)
    return matches


PROPOSED_PRIORITIES = 'Proposed priorities'
PROPOSED_ASSESSMENT = 'Proposed assessment'
STATIC_LEAVES = ('text', 'static', 'section-text')


def direct_rows(rows, parent):
    return [row for row in _visible(rows) if row['path'][:-1] == parent['path']]


def literal_paragraph(rows, paragraph, literal):
    children = [row for row in _visible(rows) if row is not paragraph and draft.inside(row, paragraph['path'])]
    values = draft.values(paragraph)
    if not children:
        return values == {literal}
    return (len(children) == 1 and children[0]['path'][:-1] == paragraph['path']
            and children[0]['role'] in STATIC_LEAVES and not (values - {literal})
            and draft.values(children[0]) == {literal})


def proposal_question(rows, item, criterion, scope, importance):
    children = sorted(direct_rows(rows, item), key=lambda row: row['path'])
    if len(children) != 3 or [row['role'] for row in children] != ['heading', 'paragraph', 'paragraph']:
        return 'review-question-items'
    title, detail, prompt = children
    if not literal_paragraph(rows, title, criterion) or not literal_paragraph(
        rows, prompt, f'Question: What do we know about {criterion}?',
    ):
        return 'review-question-wording'
    if not literal_paragraph(rows, detail, f'{scope} · {importance} · Unknown'):
        return 'review-question-scope'
    return None


def named_proposal(rows, title, roles):
    headings = _exact(rows, title, ('heading',))
    named = [row for row in _visible(rows) if row['role'] in roles and row['name'] == title]
    if len(headings) != 1 or len(named) != 1 or not literal_paragraph(rows, headings[0], title):
        return None, None
    return headings[0], named[0]


def proposed_review(rows, owner, previous):
    summary_title, summary = named_proposal(rows, PROPOSED_PRIORITIES, ('list',))
    if (summary_title is None or summary_title['path'][:-1] != owner['path']
            or summary['path'][:-1] != owner['path'] or summary_title['path'] <= previous
            or summary['path'][-1] != summary_title['path'][-1] + 1):
        return 'review-summary-group', None
    assessment_title, proposed = named_proposal(rows, PROPOSED_ASSESSMENT, REVIEW_ROLES)
    if (assessment_title is None or proposed['path'][:-1] != owner['path']
            or proposed['path'][-1] != summary['path'][-1] + 1
            or assessment_title['path'][:-1] != proposed['path']):
        return 'review-assessment-group', None
    items = sorted(direct_rows(rows, summary), key=lambda row: row['path'])
    if len(items) != 2 or any(row['role'] != 'list item' for row in items):
        return 'review-summary-items', None
    criteria = ((GENERAL, 'General', 'Essential to investigate'), (TEAM, TEAM_LABEL, 'Important'))
    owned = [summary_title, summary, assessment_title, proposed, *items]
    for item, parts in zip(items, criteria, strict=True):
        literal = ' · '.join(parts)
        children = direct_rows(rows, item)
        if (len(children) != 1 or children[0]['role'] != 'paragraph'
                or not literal_paragraph(rows, children[0], literal) or draft.values(item) - {literal}):
            return 'review-summary-wording', None
        owned.append(children[0])
    branch = [row for row in rows if draft.inside(row, proposed['path'])]
    lists = [row for row in _visible(branch) if row['role'] == 'list'
             and any(child['role'] == 'list item' for child in direct_rows(branch, row))]
    if len(lists) != 1:
        return 'review-question-items', None
    question_list = lists[0]
    parent = question_list['path'][:-1]
    if assessment_title['path'] >= question_list['path']:
        return 'review-assessment-group', None
    if parent != proposed['path']:
        containers = [row for row in direct_rows(branch, proposed) if row['path'] == parent
                      and row['role'] in ('section', 'panel', 'grouping', 'filler') and not row['name']]
        if len(containers) != 1:
            return 'review-assessment-group', None
        owned.extend(containers)
    questions = sorted(direct_rows(branch, question_list), key=lambda row: row['path'])
    if len(questions) != 2 or any(row['role'] != 'list item' for row in questions):
        return 'review-question-items', None
    owned.extend((question_list, *questions))
    for item, parts in zip(questions, criteria, strict=True):
        criterion = parts[0]
        if len(_exact(rows, criterion, ('heading',))) != 1:
            return 'review-question-wording', None
        issue = proposal_question(branch, item, *parts)
        if issue is not None:
            return issue, None
        owned.extend(sorted(direct_rows(branch, item), key=lambda row: row['path']))
    if (any(len(_exact(rows, term, TERMS)) != 1 for term in COMPONENTS)
            or not assessment(branch, (0, 0, 0, 5))):
        return 'review-totals', None
    if not comparison_preview(rows):
        return 'review-comparison', None
    return None, tuple((*_binding(row), row['role']) for row in owned)


def first_review_projection(rows, domain=None):
    owner = _one(_exact(rows, REVIEW, REVIEW_ROLES))
    previous = owner['path']
    if domain is not None:
        company = text_carriers(rows, draft.GOAL + ' · ' + draft.company_heading(domain))
        if len(company) != 1 or company[0]['path'][:-1] != owner['path']:
            return 'review-owner', None
        previous = company[0]['path']
    for warning, reason in ((FIRST_SAVE_NOTICE, 'review-first-save-notice'), (SCOPE_WARNING, 'review-scope-warning')):
        notice = text_carriers(rows, warning)
        if len(notice) != 1 or notice[0]['path'][:-1] != owner['path'] or notice[0]['path'] <= previous:
            return reason, None
        previous = notice[0]['path']
    return proposed_review(rows, owner, previous)


def criteria_review(rows):
    try:
        issue, _ = first_review_projection(rows)
    except CheckFailure:
        return False
    return issue is None


def evidence_review(rows):
    return (supported(rows) and official_judgment(rows) and literal_passage(rows, count=2) and draft.present(rows, f'{GENERAL} · General')
            and draft.present(rows, 'Record evidence · Supports this priority'))


def saved(journey):
    journey.see(None, lambda rows: len(_exact(rows, 'Change saved.', draft.NOTE_STATUSES)) == 1
                and not _exact(rows, 'Check save', draft.BUTTONS))
    journey.press('View saved priorities')


def scope_then_compare(journey, scope_step, compare_step, observe):
    with stage(scope_step, observe):
        journey.choose('View priorities', CURRENT_SCOPE, 'All priorities', TEAM_LABEL, section=CURRENT)

        def in_team(rows):
            context = _branch(rows, 'General context') if _exact(rows, 'General context', ('heading',)) else []
            main = [row for row in rows if row not in context]
            return (assessment(main, (0, 0, 0, 2))
                    and question(main, TEAM, TEAM_LABEL, 'Important')
                    and not _exact(main, GENERAL, ('heading',))
                    and question(context, GENERAL, 'General', 'Essential to investigate', unanswered=False)
                    and not _exact(context, TEAM, ('heading',)))

        journey.see(CURRENT, in_team)
        journey.choose('View priorities', CURRENT_SCOPE, TEAM_LABEL, 'All priorities', section=CURRENT)
        journey.see(CURRENT, supported)
    with stage(compare_step, observe):
        journey.press(COMPARE, section=CURRENT)
        journey.see(COMPARE, lambda rows: comparison_rows(rows)
                    and len(_exact(rows, '2 followed companies · 1 of 2 assessed', SOURCE_TEXT)) == 1)
        journey.press('Back to current priorities', section=COMPARE)
        journey.see(CURRENT, supported)


def return_company(journey, opener, *, passive, documents=None):
    app = journey.app
    journey.press('Back to company')
    company = draft.company_heading(journey.domain)
    draft.await_destination(app, company, visit='reader' if passive else 'writer', surface='company-detail')
    company_ready(app, journey.domain)
    app._word_draft_company = company
    if passive:
        tree = draft.snapshot(app)
        current = draft.scoped_control(tree, company, PRIORITIES)
        require(_binding(current) == _binding(opener), CONTROL)
        draft.require_note_focus(tree, current)
        app.visible(current)
    if documents is not None:
        draft.focus(app, (company, draft.APPLICATION_HEADING), 'Prepare an open application')
        draft.inspect_history(app, company, documents)
        note = (company, draft.NOTE_REGION)
        draft.press(app, note, 'Open private note')
        draft.opened_note_evidence(app, note, 'note', draft.NOTE)
        draft.press(app, note, 'Close private note')


def write_priorities(app, documents, observe):
    with draft.exact_inventory(app):
        with stage(WRITE_STEPS[0], observe):
            draft.validate_documents(documents)
            company_ready(app, draft.ORIGINAL, fresh=True, first=True)
            journey, opener = enter(app, draft.ORIGINAL, first=True)

            def empty_fault(rows):
                if not draft.present(rows, 'No priorities saved for this goal.'):
                    return 'empty-wording'
                return assessment_fault(rows, (0, 0, 0, 0))

            journey.see(CURRENT, None, first_fault=empty_fault)
        with stage(WRITE_STEPS[1], observe):
            with criteria_check('set'):
                criteria_opener = journey.press('Set priorities', section=CURRENT)
            editor = 'Set priorities'
            with criteria_check('first-wording'):
                journey.fill_first_wording(criteria_opener, GENERAL)
            with criteria_check('first-weight'):
                journey.choose('Importance 1', WEIGHTS, WEIGHTS[0], WEIGHTS[2], section=editor)
            with criteria_check('add'):
                journey.press('Add priority', section=editor)
            with criteria_check('second-wording'):
                journey.fill(editor, 'Priority 2 wording', TEAM)
            with criteria_check('second-scope'):
                journey.choose('Scope 2', ('General', 'Named team'), 'General', 'Named team', section=editor)
            with criteria_check('team-name'):
                journey.fill(editor, 'Team name 2', 'Platform')
            with criteria_check('second-weight'):
                journey.choose('Importance 2', WEIGHTS, WEIGHTS[0], WEIGHTS[1], section=editor)
            with criteria_check('submit'):
                journey.press('Review changes', section=editor, prove=editor_fields)
            with criteria_check('review-arrival'):
                journey.see(REVIEW, criteria_review, initial_review=True)
        with stage(WRITE_STEPS[2], observe):
            journey.press('Save reviewed change', section=REVIEW, prove=criteria_review)
            saved(journey)
            journey.see(CURRENT, lambda rows: unanswered(rows) and draft.present(rows, 'Priority revision 1 · Evidence revision 0'))
        with stage(WRITE_STEPS[3], observe):
            journey.press('Record evidence', section=CURRENT)
            editor = 'Record evidence'
            journey.choose('Criterion', ('Choose criterion', f'{GENERAL} · General', f'{TEAM} · {TEAM_LABEL}'),
                           'Choose criterion', f'{GENERAL} · General', section=editor)
            journey.choose('Direction', DIRECTIONS, DIRECTIONS[0], DIRECTIONS[1], section=editor)
            journey.choose('Evidence source', SOURCE_CHOICES, 'Personal quotation', SOURCE_CHOICES[2], section=editor)
            journey.see(editor, literal_passage)
            journey.press('Review changes', section=editor, prove=lambda rows: editor_fields(rows, evidence=True))
            journey.see(REVIEW, evidence_review)
        with stage(WRITE_STEPS[4], observe):
            journey.press('Save reviewed change', section=REVIEW, prove=evidence_review)
            saved(journey)
            journey.see(CURRENT, lambda rows: supported(rows) and official_judgment(rows)
                        and draft.present(rows, 'Priority revision 1 · Evidence revision 1'))
        scope_then_compare(journey, WRITE_STEPS[5], WRITE_STEPS[6], observe)
        with stage(WRITE_STEPS[7], observe):
            return_company(journey, opener, passive=False, documents=documents)


def read_priorities(app, documents, observe):
    with draft.exact_inventory(app):
        with stage(READ_STEPS[0], observe):
            draft.validate_documents(documents)
            peer = draft.company_heading(draft.PEER)
            panel = (peer, draft.NOTE_REGION)
            draft.opened_note_evidence(app, panel, 'peer', 'No private note saved.')
            draft.press(app, panel, 'Close private note')
            journey, opener = enter(app, draft.PEER)
            journey.see(CURRENT, lambda rows: unanswered(rows) and not official_judgment(rows)
                        and not _exact(rows, ORIGINAL_URL))
            return_company(journey, opener, passive=True)
            draft.press(app, peer, 'Go back to the list')
            app._word_draft_company = None
        with stage(READ_STEPS[1], observe):
            require(draft.open_company(app, draft.ORIGINAL) == draft.company_heading(draft.ORIGINAL), CONTROL)
            journey, opener = enter(app, draft.ORIGINAL)
        with stage(READ_STEPS[2], observe):
            journey.see(CURRENT, lambda rows: supported(rows)
                        and draft.present(rows, 'Priority revision 1 · Evidence revision 1'))
        with stage(READ_STEPS[3], observe):
            journey.see(CURRENT, official_judgment)
            journey.press(COMPARE, section=CURRENT)
            journey.see(COMPARE, comparison_rows)
            journey.press('Back to current priorities', section=COMPARE)
        with stage(READ_STEPS[4], observe):
            return_company(journey, opener, passive=True, documents=documents)
