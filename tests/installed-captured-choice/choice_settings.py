"""Return from Settings to the original selected application without a second choice."""

from installed_desktop_window import BUTTONS, controls, in_view, require, text_values
from installed_inbox_receipts import GOAL, OTHER_GOAL

from choice_packet import selected


def owns(rows, name, viewport):
    buttons = controls(rows, name, BUTTONS)
    return (len(buttons) == 1 and 'FOCUSED' in buttons[0]['states']
            and in_view(buttons[0], viewport))


def settings_ready(rows, viewport):
    headings = [row for row in rows if row['role'] == 'heading' and row['name'] == 'Settings'
                and 'VISIBLE' in row['states']]
    return (len(headings) == 1 and 'FOCUSED' in headings[0]['states'] and in_view(headings[0], viewport)
            and all(len(controls(rows, name, BUTTONS)) == 1 for name in
                    ('Connections', 'Portal passwords', 'Career documents', 'Kareero Companion', 'Back')))


def same_selection(rows, first, second):
    visible = {value for row in rows if 'VISIBLE' in row['states'] for value in text_values(row)}
    return ('Agent session' in visible and GOAL in visible and OTHER_GOAL not in visible
            and selected(rows, first, second))


def settings_return(window, first, second, mark):
    reason = 'choice-settings-open'
    window.focus('Settings', BUTTONS, reason)
    before = window.snapshot()
    require(owns(before, 'Settings', window.client()) and same_selection(before, first, second), reason)
    window.key('Return', reason)
    tree = window.wait(lambda rows: settings_ready(rows, window.client()), reason)
    require(settings_ready(tree, window.client()), reason)
    mark('settings-opened')

    reason = 'choice-settings-return'
    window.focus('Back', BUTTONS, reason)
    before = window.snapshot()
    require(owns(before, 'Back', window.client())
            and len(controls(before, 'Kareero Companion', BUTTONS)) == 1, reason)
    window.key('Return', reason)
    # Check the restored opener without moving focus while Agent reloads.
    window.return_focus('Settings')

    def returned(rows):
        require(owns(rows, 'Settings', window.client()), reason)
        return same_selection(rows, first, second)

    window.wait(returned, reason)
    require(returned(window.snapshot()), reason)
    mark('same-agent-choice-restored')
