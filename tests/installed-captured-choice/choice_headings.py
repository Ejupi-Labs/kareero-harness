"""Read version context at the two real saved-document headings."""

from installed_desktop_window import BUTTONS, controls, in_view, normalize, require, text_values
from installed_inbox_check import CheckFailure

from choice_stages import HEADING_FAILURES as FAILURES


def values(row):
    return {normalize(value) for value in text_values(row) if normalize(value)}


def heading_failure(rows, viewport, title, label):
    """Classify the same sample used for acceptance, without exporting its text."""
    headings = [(i, row) for i, row in enumerate(rows) if row['role'] == 'heading'
                and {'VISIBLE', 'FOCUSED'} <= row['states']]
    if len(headings) != 1 or values(headings[0][1]) != {title}:
        return 'identity'
    position, heading = headings[0]
    # The stock projection concatenates native description and described-by
    # relation text; WebKit may expose the same caption through both.
    description = normalize(heading.get('description', ''))
    if description not in (label, label + ' ' + label):
        return 'description'
    if not in_view(heading, viewport):
        return 'viewport'
    previous_heading = max((i for i, row in enumerate(rows[:position])
                            if row['role'] == 'heading' and 'VISIBLE' in row['states']), default=-1)
    # Do not discard conflicting or clipped copies before checking uniqueness.
    carriers = set()
    last = None
    for i in range(previous_heading + 1, position):
        row = rows[i]
        texts = values(row)
        if not any(text.startswith('Version ') for text in texts):
            continue
        role = row['role']
        if (texts != {label} or role not in {'label', 'paragraph', 'section-text', 'static', 'text'}
                or row['states'] & {'FOCUSED', 'FOCUSABLE', 'EDITABLE'} or role in carriers
                or (last is not None and i != last + 1)):
            return 'caption'
        if not in_view(row, viewport):
            return 'viewport'
        if last is not None and rows[last]['rect'] != row['rect']:
            return 'placement'
        carriers.add(role)
        last = i
    if last is None:
        return 'caption'
    a, b = rows[last]['rect'], heading['rect']
    if not (a[1] + a[3] <= b[1] and a[0] < b[0] + b[2] and b[0] < a[0] + a[2]):
        return 'placement'
    return None


def heading_visible(rows, viewport, title, label):
    return heading_failure(rows, viewport, title, label) is None


def wait_for_heading(window, title, label, reason):
    failure = 'identity'

    def ready(rows):
        nonlocal failure
        failure = heading_failure(rows, window.client(), title, label)
        return failure is None

    try:
        tree = window.wait(ready, reason, seconds=3)
    except CheckFailure as stopped:
        if stopped.reason != reason:
            raise
        raise CheckFailure(reason + '-' + failure) from None
    if not ready(tree):
        raise CheckFailure(reason + '-' + failure)


def read_headings(window, version, latest):
    require(type(version) is int and version > 0 and type(latest) is bool, 'choice-cv-heading')
    label = f"Version {version} · {'Latest saved' if latest else 'Earlier copy'}"
    for title, action, reason in (('CV', 'Read CV', 'choice-cv-heading'),
                                  ('Cover letter', 'Read cover letter', 'choice-letter-heading')):
        focus = reason + '-action-focus'
        window.focus(action, BUTTONS, focus)
        current = window.snapshot()
        selected = controls(current, action, BUTTONS)
        require(len(selected) == 1 and 'FOCUSED' in selected[0]['states'] and in_view(selected[0], window.client()), focus)
        window.key('Return', reason + '-activation')
        wait_for_heading(window, title, label, reason)
