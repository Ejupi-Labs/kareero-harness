"""Use ordinary Agent and goal history controls for the earlier Panta Word CV."""

import re

import installed_sourced_cv_window as cv
import installed_panta_cv_history as history


def open_goal(window, seed):
    reason = 'sourced-cv-goal'
    cv.activate(window, f"Open goal, {seed['goalTitle']}, Most recent goal", reason)
    cv.observe_exact(window, seed['goalTitle'], reason, {'heading'})
    window.wait(lambda tree: len(cv.named_controls(tree, 'Back to Today', cv.BUTTONS)) == 1, reason)


def agent_candidate(tree, seed):
    reason = 'panta-cv-publication'
    labels = [cv.picker_name(cv.publication(seed, key), agent=True) for key in ('chosen', 'namesake')]
    chosen, namesake = (cv.unique(cv.named_controls(tree, label, cv.BUTTONS), reason) for label in labels)
    all_publications = cv.named_controls(tree, re.compile(r'.+ · Publication .+ / .+ / .+'), cv.BUTTONS)
    cv.require(chosen != namesake and len(all_publications) == 2, reason)
    return chosen


def focus_agent_candidate(window, seed):
    reason = 'panta-cv-publication'
    selector = lambda tree: [agent_candidate(tree, seed)]
    cv.focus_choice(window, selector, reason)
    cv.require(cv.in_view(cv.focused(window.snapshot(), selector, reason), window.client()), reason)


def open_saved_draft(window, seed):
    reason = 'sourced-cv-open'
    cv.grant(seed, 1)
    cv.activate(window, 'Prepare a document from confirmed facts', reason)
    cv.grant(seed, 1)
    cv.activate(window, 'Open saved CV draft', reason)
    cv.arrived(window, lambda tree: cv.readonly(tree, 'Campaign CV draft', {'heading'}), reason)


def enter_agent(window, seed, mark):
    open_goal(window, seed)
    mark('agent-goal-opened')
    reason = 'panta-cv-publication'
    cv.activate(window, 'Open agent session', reason)
    cv.activate(window, 'Review campaign documents', reason)
    cv.observe_exact(window, 'Campaign document packet', reason, {'heading'})

    def candidates(tree):
        agent_candidate(tree, seed)
        return {key: [cv.unique(cv.named_controls(tree, cv.picker_name(cv.publication(seed, key), agent=True),
                                                 cv.BUTTONS), reason)] for key in ('chosen', 'namesake')}

    cv.read_groups(window, candidates, reason)
    focus_agent_candidate(window, seed)
    cv.grant(seed, 1)
    window.key('Return', reason)
    mark('agent-publication-selected')
    open_saved_draft(window, seed)


def shortlist_name(observation):
    source = ' · '.join(part for part in (observation['organization'], observation['location'],
                        'Panta · ' + cv.identity(observation)) if part)
    return f"Prepare application · {observation['title']} · {source}", source


def shortlist_details(tree, seed):
    reason = 'panta-cv-publication'
    all_publications = cv.named_controls(tree, re.compile(r'Prepare application · .+ · Panta · .+ / .+ / .+'),
                                         cv.BUTTONS)
    cv.require(len(all_publications) == 2, reason)
    result = {}
    for key in ('chosen', 'namesake'):
        observation = cv.publication(seed, key)
        label, source = shortlist_name(observation)
        control = cv.unique(cv.named_controls(tree, label, cv.BUTTONS), reason)
        owner = cv.nearest_item(tree, control)
        cv.require(owner is not None, reason)
        rows = cv.children(tree, owner)
        result[key + '-title'] = [cv.exact_value(rows, observation['title'], reason, {'heading'})]
        result[key + '-publication'] = [cv.exact_value(rows, source, reason), control]
    return result


def direct_picker(tree, seed):
    observation = cv.publication(seed, 'chosen')
    context = ' · '.join(part for part in (observation['title'], observation['organization'],
                        'Panta · ' + cv.identity(observation)) if part)
    result = []
    for control in cv.named_controls(tree, 'Review documents for this vacancy', cv.BUTTONS):
        owner = cv.nearest_item(tree, control)
        if owner is not None:
            rows = cv.children(tree, owner)
            if len(cv.readonly(rows, context)) == 1 or context in cv.text_values(owner):
                result.append(control)
    return result


def enter_current_direct(window, seed, mark):
    reason = 'panta-cv-publication'
    cv.grant(seed, 1)
    cv.observe_exact(window, 'Campaign shortlist', reason, {'heading'})
    cv.read_groups(window, lambda tree: shortlist_details(tree, seed), reason)
    label, _ = shortlist_name(cv.publication(seed, 'chosen'))
    selector = lambda tree: cv.named_controls(tree, label, cv.BUTTONS)
    cv.focus_choice(window, selector, reason)
    tree = window.snapshot()
    shortlist_details(tree, seed)
    cv.require(cv.in_view(cv.focused(tree, selector, reason), window.client()), reason)
    window.key('Return', reason)
    cv.observe_exact(window, 'Campaign document packet', reason, {'heading'})
    selector = lambda tree: direct_picker(tree, seed)
    window.wait(lambda tree: bool(selector(tree)), reason)
    cv.focus_choice(window, selector, reason)
    tree = window.snapshot()
    cv.require(len(cv.named_controls(tree, 'Review documents for this vacancy', cv.BUTTONS)) == 1, reason)
    cv.require(cv.in_view(cv.focused(tree, selector, reason), window.client()), reason)
    observation = cv.publication(seed, 'chosen')
    context = ' · '.join(part for part in (observation['title'], observation['organization'],
                        'Panta · ' + cv.identity(observation)) if part)
    window.observe(context, reason=reason)
    cv.require(cv.in_view(cv.focused(window.snapshot(), selector, reason), window.client()), reason)
    cv.grant(seed, 1)
    window.key('Return', reason)
    mark('history-current-publication-selected')
    open_saved_draft(window, seed)


def save_order(window, seed, moved_fact, order, revision, revised, prefix, mark):
    reason = 'sourced-cv-order-move'
    label = cv.group_label(seed['facts'][moved_fact])
    cv.activate(window, 'Move down ' + label, reason)
    cv.verify_draft(window, seed, order, revision, revised)
    cv.observe_exact(window, label + ' moved to position 2 of 2. Unsaved order.', reason)
    cv.read_draft(window, seed, order, revision, revised)
    cv.focus_named(window, 'Save order', cv.BUTTONS, reason)
    cv.draft_details(window.snapshot(), seed, order, revision, revised)
    mark(prefix + '-order-reviewed')
    cv.grant(seed, 1)
    reason = 'sourced-cv-order-save'
    window.key('Return', reason)
    cv.verify_draft(window, seed, order, revision + 1, revised)
    cv.observe_exact(window, f'Saved revision {revision + 1}.', reason)
    control = cv.unique(cv.named_controls(window.snapshot(), 'Save order', cv.BUTTONS, enabled=False), reason)
    cv.require(not cv.AVAILABLE <= control['states'], reason)
    cv.read_draft(window, seed, order, revision + 1, revised)
    mark(prefix + '-order-saved')


def save_wording(window, seed, mark):
    fact = seed['facts'][0]
    reason = 'sourced-cv-occurrence-focus'
    cv.draft_details(window.snapshot(), seed, (1, 0), 2, False)
    target = cv.opener(fact, 2)
    cv.activate(window, target, reason)
    cv.field_arrival(window, fact, cv.ORIGINAL)
    mark('agent-a2-focused')

    reason = 'sourced-cv-field-input'
    window.key('ctrl+a', reason)
    window.active()
    cv.input_command('xdotool', 'type', '--clearmodifiers', '--delay', '8', cv.REVISED, reason=reason)
    field = lambda tree: cv.named_controls(tree, 'Your CV wording', cv.ENTRIES)
    window.wait(lambda tree: any(node['text'] == cv.REVISED and 'FOCUSED' in node['states']
                                for node in field(tree)), reason)
    cv.require(cv.focused(window.snapshot(), field, reason)['text'] == cv.REVISED, reason)
    cv.grant(seed, 1)
    cv.activate(window, 'Review wording', 'sourced-cv-review')
    review_heading = lambda tree: cv.readonly(tree, 'Review CV wording', {'heading'})
    cv.arrived(window, review_heading, 'sourced-cv-review')
    cv.read_groups(window, lambda tree: cv.review_details(tree, fact, False), 'sourced-cv-review', review_heading)
    cv.reveal_focused(window, review_heading, 'sourced-cv-review')
    reason = 'sourced-cv-accuracy'
    window.key('Tab', reason)
    cv.require('CHECKED' not in cv.arrived_named(window, cv.ACCURACY, cv.CHECKBOXES, reason)['states'], reason)
    window.key('Tab', reason)
    disabled = cv.arrived(window, lambda tree: cv.named_controls(tree, 'Save CV wording', cv.BUTTONS, enabled=False), reason)
    cv.require(not cv.AVAILABLE <= disabled['states'], reason)
    window.key('shift+Tab', reason)
    cv.require('CHECKED' not in cv.arrived_named(window, cv.ACCURACY, cv.CHECKBOXES, reason)['states'], reason)
    window.key('space', reason)
    cv.wait_details(window, lambda tree: cv.review_details(tree, fact, True), reason)
    cv.require('CHECKED' in cv.arrived_named(window, cv.ACCURACY, cv.CHECKBOXES, reason)['states'], reason)
    window.key('Tab', reason)
    cv.arrived_named(window, 'Save CV wording', cv.BUTTONS, reason)
    cv.review_details(window.snapshot(), fact, True)
    mark('agent-wording-reviewed')
    cv.grant(seed, 1)
    reason = 'sourced-cv-wording-save'
    window.key('Return', reason)
    cv.arrived_named(window, target, cv.BUTTONS, reason)
    cv.verify_draft(window, seed, (1, 0), 3, True)

    def saved(tree):
        control = cv.focused(tree, lambda rows: cv.named_controls(rows, target, cv.BUTTONS), reason)
        owner = cv.nearest_item(tree, control)
        cv.require(owner is not None, reason)
        return any(node['role'] in cv.VALUES and cv.in_view(node, window.client()) and
                   any(re.fullmatch(r'CV wording saved in revision 3\. Local editor · .+', value)
                       for value in cv.text_values(node)) for node in cv.children(tree, owner))

    window.wait(saved, reason)
    cv.read_draft(window, seed, (1, 0), 3, True)
    mark('agent-wording-saved')


def save_word_file(window, seed, mark):
    reason = 'panta-cv-file-review'
    cv.grant(seed, 1)
    cv.activate(window, 'Review CV file', reason)
    cv.wait_details(window, history.reviewed_file, reason)
    cv.arrived_named(window, history.SAVE, cv.BUTTONS, reason)
    tree = window.snapshot()
    submit = history.reviewed_file(tree)
    note = cv.exact_value(tree, history.REVIEWED, reason)
    cv.require(cv.in_view(submit, window.client()) and cv.in_view(note, window.client()), reason)
    cv.require('FOCUSED' in submit['states'], reason)
    mark('agent-file-reviewed')
    cv.grant(seed, 1)
    reason = 'panta-cv-file-save'
    window.key('Return', reason)
    tree = cv.wait_details(window, lambda rows: history.live_file(rows, seed), reason)
    identity, _ = history.live_file(tree, seed)

    def file_details(rows):
        observed, groups = history.live_file(rows, seed)
        cv.require(observed == identity, reason)
        return groups

    cv.read_groups(window, file_details, reason)
    cv.verify_draft(window, seed, (1, 0), 3, True)
    mark('agent-file-saved')
    return identity


def prepare(window, seed_receipt, mark):
    seed = seed_receipt
    cv.grant(seed, 386)
    enter_agent(window, seed, mark)
    heading = lambda tree: cv.readonly(tree, 'Campaign CV draft', {'heading'})
    cv.read_draft(window, seed, (0, 1), 1, False, heading)
    cv.reveal_focused(window, heading, 'sourced-cv-draft')
    mark('agent-draft-opened')
    save_order(window, seed, 0, (1, 0), 1, False, 'agent-first', mark)
    save_wording(window, seed, mark)
    version, byte_length = save_word_file(window, seed, mark)
    history.inspect_and_compare(window, seed, version, byte_length, 'agent', mark)
    cv.verify_draft(window, seed, (1, 0), 3, True)
    save_order(window, seed, 1, (0, 1), 3, True, 'agent-later', mark)
    reason = 'panta-cv-current-draft'
    tree = window.snapshot()
    cv.require(bool(cv.named_controls(tree, 'Review CV file', cv.BUTTONS)) and
               not cv.named_controls(tree, history.action_label('Inspect exported CV', version), cv.BUTTONS), reason)
    return version, byte_length


def reopen(window, seed_receipt, confirmed, mark):
    seed = seed_receipt
    cv.grant(seed, 172)
    reason = 'panta-cv-history-review'
    cv.require(history.ID.fullmatch(confirmed.file_version) and history.ID.fullmatch(confirmed.saved_operation)
               and history.DIGEST.fullmatch(confirmed.content_digest) and type(confirmed.byte_length) is int
               and confirmed.byte_length > 0 and confirmed.file_version != seed['letter']['file']['fileVersionId'], reason)
    open_goal(window, seed)
    mark('history-goal-opened')
    cv.activate(window, 'Document review history', reason)
    cv.observe_exact(window, 'Document review history', reason, {'heading'})
    mark('history-opened')
    history.open_review(window, seed, confirmed)
    mark('history-review-selected')
    history.inspect_and_compare(window, seed, confirmed.file_version, confirmed.byte_length, 'history', mark, confirmed)
    cv.activate(window, 'Back to goal', reason)
    cv.observe_exact(window, seed['goalTitle'], reason, {'heading'})
    mark('history-goal-returned')
    enter_current_direct(window, seed, mark)
    cv.read_draft(window, seed, (0, 1), 4, True)
    reason = 'panta-cv-current-draft'
    tree = window.snapshot()
    cv.require(len(cv.named_controls(tree, 'Review CV file', cv.BUTTONS)) == 1 and
               not cv.named_controls(tree, history.action_label('Inspect exported CV', confirmed.file_version), cv.BUTTONS), reason)
    mark('history-current-draft-verified')
