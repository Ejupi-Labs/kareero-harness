"""Read version context at the two real saved-document headings."""

from installed_desktop_window import BUTTONS, controls, in_view, normalize, require, text_values

from choice_stages import HEADING_FAILURES as FAILURES


def heading_visible(rows, viewport, title, label):
    """Check only what the stock AT-SPI projection actually exposes."""
    headings = [row for row in rows if row['role'] == 'heading' and row['name'] == title
                and 'VISIBLE' in row['states'] and 'FOCUSED' in row['states']]
    if len(headings) != 1:
        return False
    heading = headings[0]
    # The stock projection concatenates native description and described-by
    # relation text; WebKit may expose the same caption through both.
    description = normalize(heading.get('description', ''))
    if description not in (label, label + ' ' + label) or not in_view(heading, viewport):
        return False
    position = rows.index(heading)
    previous_heading = max((i for i, row in enumerate(rows[:position])
                            if row['role'] == 'heading' and 'VISIBLE' in row['states']), default=-1)
    candidates = [row for row in rows[previous_heading + 1:position]
                  if row['role'] != 'heading' and 'VISIBLE' in row['states'] and
                  label in text_values(row) and in_view(row, viewport)]
    if len(candidates) != 1:
        return False
    caption = candidates[0]
    a, b = caption.get('rect'), heading.get('rect')
    return (a is not None and b is not None and a[1] + a[3] <= b[1] and
            a[0] < b[0] + b[2] and b[0] < a[0] + a[2])


def read_headings(window, version, latest):
    require(type(version) is int and version > 0 and type(latest) is bool, 'choice-cv-heading')
    label = f"Version {version} · {'Latest saved' if latest else 'Earlier copy'}"
    for title, action, reason in (('CV', 'Read CV', 'choice-cv-heading'),
                                  ('Cover letter', 'Read cover letter', 'choice-letter-heading')):
        window.focus(action, BUTTONS, reason)
        current = window.snapshot()
        selected = controls(current, action, BUTTONS)
        require(len(selected) == 1 and 'FOCUSED' in selected[0]['states'] and in_view(selected[0], window.client()), reason)
        window.key('Return', reason)
        tree = window.wait(lambda rows: heading_visible(rows, window.client(), title, label), reason, seconds=3)
        require(heading_visible(tree, window.client(), title, label), reason)
