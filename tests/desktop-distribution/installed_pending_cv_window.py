"""Use the ordinary installed CV controls for one interrupted Word save."""

import installed_sourced_cv_window as cv
import installed_panta_cv_window as panta
import installed_panta_cv_history as history
from installed_pending_cv_phases import PREPARE_STEPS, REOPEN_STEPS, FAILURES


def pending_details(tree, reason, *, cold=False, checked=False):
    """Require the real unresolved control and the specific current feedback."""
    _, rows = history.after_heading(tree, 'CV file', reason)
    cv.unique(cv.named_controls(rows, 'Check this file save', cv.BUTTONS), reason)
    cv.require(not cv.named_controls(rows, history.SAVE, cv.BUTTONS, enabled=False), reason)
    cv.require(not cv.named_controls(rows, 'Review CV file', cv.BUTTONS, enabled=False), reason)
    cv.require(not any(value.startswith('Saved file version ') for row in rows for value in cv.text_values(row)), reason)
    if cold:
        cv.exact_value(rows, 'CV file save unconfirmed', reason, {'heading'})
        expected = ('Revision 3. No saved file was confirmed. You can check it again.' if checked
                    else 'Revision 3. Check the original file save.')
    else:
        expected = 'This file save is unconfirmed. Check this file save for its receipt.'
    cv.exact_value(rows, expected, reason)
    return cv.unique(cv.named_controls(rows, 'Check this file save', cv.BUTTONS), reason)


def prepare(window, seed_receipt, mark, reserve):
    seed = seed_receipt
    cv.grant(seed, 386)
    panta.enter_agent(window, seed, mark)
    heading = lambda tree: cv.readonly(tree, 'Campaign CV draft', {'heading'})
    cv.read_draft(window, seed, (0, 1), 1, False, heading)
    cv.reveal_focused(window, heading, 'sourced-cv-draft')
    mark('agent-draft-opened')
    panta.save_order(window, seed, 0, (1, 0), 1, False, 'agent-first', mark)
    panta.save_wording(window, seed, mark)
    reason = 'panta-cv-file-review'
    cv.grant(seed, 1)
    cv.activate(window, 'Review CV file', reason)
    cv.wait_details(window, history.reviewed_file, reason)
    cv.arrived_named(window, history.SAVE, cv.BUTTONS, reason)
    tree = window.snapshot()
    submit = history.reviewed_file(tree)
    note = cv.exact_value(tree, history.REVIEWED, reason)
    cv.require('FOCUSED' in submit['states'] and cv.in_view(submit, window.client()) and
               cv.in_view(note, window.client()), reason)
    mark('agent-file-reviewed')
    cv.grant(seed, 1)
    reason = 'pending-cv-save'
    with reserve():
        tree = window.snapshot()
        submit = history.reviewed_file(tree)
        cv.require('FOCUSED' in submit['states'] and cv.in_view(submit, window.client()), reason)
        window.key('Return', reason)
        tree = cv.wait_details(window, lambda rows: pending_details(rows, reason), reason)
        pending_details(tree, reason)
        mark('agent-file-unconfirmed')
    mark('agent-reservation-retired')


def reopen(window, seed_receipt, mark):
    seed = seed_receipt
    cv.grant(seed, 172)
    panta.open_goal(window, seed)
    mark('pending-goal-opened')
    panta.enter_current_direct(window, seed, mark)
    cv.read_draft(window, seed, (1, 0), 3, True)
    reason = 'pending-cv-reopen'
    tree = cv.wait_details(window, lambda rows: pending_details(rows, reason, cold=True), reason)
    pending_details(tree, reason, cold=True)
    mark('pending-draft-verified')
    reason = 'pending-cv-check'
    cv.focus_named(window, 'Check this file save', cv.BUTTONS, reason)
    tree = window.snapshot()
    check = pending_details(tree, reason, cold=True)
    cv.require('FOCUSED' in check['states'] and cv.in_view(check, window.client()), reason)
    window.key('Return', reason)
    tree = cv.wait_details(window, lambda rows: pending_details(rows, reason, cold=True, checked=True), reason)
    pending_details(tree, reason, cold=True, checked=True)
    cv.verify_draft(window, seed, (1, 0), 3, True)
    cv.require(len(cv.named_controls(tree, 'Back to document preparation', cv.BUTTONS)) == 1, reason)
    cv.focus_named(window, 'Back to document preparation', cv.BUTTONS, reason, reverse=True)
    cv.arrived_named(window, 'Back to document preparation', cv.BUTTONS, reason)
    mark('pending-file-checked')
