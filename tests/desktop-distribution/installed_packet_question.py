"""Follow the keyboard to the exact editable answer before sending any text."""

import time

from installed_form_reader import tree_index


QUESTION = "Why are you applying?"
REQUIRED = {"VISIBLE", "SENSITIVE", "ENABLED", "EDITABLE"}
KEYBOARD_FOCUS = {"FOCUSED", "FOCUSABLE"}
FOCUSED_CONTAINERS = {"scroll pane", "document web"}
UNRELATED_INCLUDES = {
    "Include the saved session note": "include-session-note",
    "Include the selected saved vacancy": "include-saved-vacancy",
}
INCLUDE_SHAPE_DETAILS = ("include-duplicate-wording", "include-extra-prefix", "include-extra-suffix", "include-extra-around")
INCLUDE_CHANGED_DETAILS = ("include-empty-name", *INCLUDE_SHAPE_DETAILS, "include-replacement")
CONTRIBUTION_DETAILS = (
    "empty-list", "caption-only", "include-changed", *INCLUDE_CHANGED_DETAILS,
    *UNRELATED_INCLUDES.values(), "include-unrelated-both", "next-unnamed", "next-review",
    "next-choice", "next-other", "next-unfocused", "deadline",
)


def form_name(node, role, roles):
    # A new editor replaces all its controls. Refresh the reader's view of
    # their names and states without changing any selection in the app.
    if role in roles:
        node.clear_cache()
    return node.name or ""


def field_candidates(rows, name):
    return [row for row in rows if name in (row["name"], row.get("labelled_by"))
            and ({"FOCUSABLE", "FOCUSED", "EDITABLE"} & row["states"] or row["role"] == "check box")]


def field_choices(rows, name, roles):
    required = {"VISIBLE", "SENSITIVE", "ENABLED"}
    if roles == ("entry", "text"):
        required |= {"EDITABLE"}
    return [node for node in rows if node["role"] in roles and node["name"] == name
            and node.get("labelled_by") == name and required <= node["states"]
            and {"FOCUSABLE", "FOCUSED"} & node["states"]]


def focused_control(rows):
    """Return the unique keyboard control and whether navigation is unambiguous."""
    try:
        index = tree_index(rows)
    except (ValueError, TypeError):
        return None, False

    def structural(row):
        return row["role"] in FOCUSED_CONTAINERS and "EDITABLE" not in row["states"]

    focused = [row for row in rows if KEYBOARD_FOCUS <= row["states"]]
    if not focused:
        return None, True
    controls = [row for row in focused if not structural(row)]
    if len(controls) > 1:
        return None, False
    # When a scroll pane or document alone owns focus, ordinary Tab is still
    # possible. A structural focus chain is never a form-control target.
    target = controls[0] if controls else max(focused, key=lambda row: row["depth"])
    ancestors = set()
    parent = target["parent"]
    while parent is not None:
        ancestors.add(parent)
        parent = index[parent]["parent"]
    if any(row is not target and (not structural(row) or row["id"] not in ancestors) for row in focused):
        return None, False
    return (target if controls else None), True


def owns_keyboard(rows, target):
    current, unambiguous = focused_control(rows)
    return unambiguous and target is not None and current is target


def answers(rows, roles):
    return field_choices(rows, QUESTION, roles)


def field_reason(reason):
    if reason.startswith("first-fact-field-"):
        return reason
    if reason == "packet-fact-selection":
        return "packet-fact"
    if reason == "capture-packet-fact":
        return "capture-fact"
    if reason in ("packet-motivation", "capture-packet-motivation", "packet-motivation-approval",
                  "capture-packet-approval", "packet-cv-wording", "packet-letter-wording", "capture-packet-wording"):
        return reason
    return None


def reach_answer(window, roles, reason, require):
    return reach_field(window, QUESTION, roles, reason, require, return_from_fact=True)


def include_detail(value, expected):
    """Classify changed Include text for refusal diagnostics, never for a match."""
    if not value or value == expected:
        return None
    if value in UNRELATED_INCLUDES:
        return UNRELATED_INCLUDES[value]
    contribution = expected.removeprefix("Include ")
    if value.count(expected) > 1 or (expected in value and value.count(contribution) > 1):
        return "include-duplicate-wording"
    if expected in value:
        if value.startswith(expected):
            return "include-extra-suffix"
        if value.endswith(expected):
            return "include-extra-prefix"
        return "include-extra-around"
    if value.startswith("Include ") or value == contribution:
        return "include-replacement"
    return None


class ContributionObservation:
    """Distinguish a missing fact from an inaccessible choice on failure only."""

    def __init__(self):
        self.empty = self.caption = self.after_approval = False
        self.include_details = set()
        self.next_control = None

    def observe(self, rows, expected, current):
        if self.after_approval and self.next_control is None:
            if current is None:
                self.next_control = "next-unfocused"
            elif current["role"] == "check box":
                self.next_control = "next-choice" if current["name"] else "next-unnamed"
            elif current["name"] == "Review CV and cover letter" and current["role"] == "push button":
                self.next_control = "next-review"
            else:
                self.next_control = "next-other"
        self.after_approval = bool(current and current["role"] == "check box" and
                                   current["name"] == "I approve this motivation for the letter")
        for row in rows:
            values = (row["name"], row.get("text", ""))
            if row["role"] == "check box":
                actual, label = row["name"], row.get("labelled_by", "")
                actual_detail = include_detail(actual, expected)
                label_detail = include_detail(label, expected)
                self.include_details.update(detail for detail in (actual_detail, label_detail) if detail)
                if not actual and label_detail in INCLUDE_CHANGED_DETAILS:
                    self.include_details.add("include-empty-name")
            elif "VISIBLE" in row["states"]:
                self.caption |= expected in values
                self.empty |= ("Which project or job supports this application? Add and confirm it in Career profile, "
                               "then return to this listing.") in values

    def detail(self, deadline):
        if self.empty:
            return "empty-list"
        for detail in INCLUDE_CHANGED_DETAILS:
            if detail in self.include_details:
                return detail
        if self.caption:
            return "caption-only"
        unrelated = self.include_details.intersection(UNRELATED_INCLUDES.values())
        if len(unrelated) == 2:
            return "include-unrelated-both"
        if unrelated:
            return next(iter(unrelated))
        return self.next_control or ("deadline" if deadline else None)


def reach_field(window, name, roles, reason, require, return_from_fact=False):
    # Follow the keyboard from the current real focus. A target may be absent
    # or offscreen until ordinary Tab navigation reaches it.
    deadline = time.monotonic() + 28
    named = matched = wrong_role = conflict = other_focus = False
    conflict_detail = None
    contribution = ContributionObservation() if reason in ("packet-fact", "capture-fact") else None
    timed_out = False
    reverse = False
    for attempt in range(25):
        rows = window.snapshot()
        current, unambiguous = focused_control(rows)
        if attempt == 0 and return_from_fact:
            reverse = bool(unambiguous and current and current["role"] == "check box"
                           and current["name"].startswith("Include ") and current.get("labelled_by") == current["name"]
                           and "CHECKED" in current["states"])
        require(len(field_candidates(rows, name)) <= 1, reason + "-duplicate")
        choices = field_choices(rows, name, roles)
        if choices and "FOCUSED" in choices[0]["states"]:
            require(owns_keyboard(rows, choices[0]),
                    reason + "-focus")
            return window.focused_in_view(name, roles, reason + "-clipped")
        matched |= bool(choices)
        for row in rows:
            actual, label = row["name"], row.get("labelled_by", "")
            if row["role"] in roles:
                named |= actual == name
                other_focus |= actual != name and {"FOCUSED", "FOCUSABLE"} <= row["states"]
                if name in (actual, label) and actual != label and bool(
                        {"FOCUSED", "FOCUSABLE", "EDITABLE"} & row["states"] or row["role"] == "check box"):
                    conflict = True
                    if contribution:
                        shape = include_detail(label if actual == name else actual, name)
                        if shape in INCLUDE_SHAPE_DETAILS:
                            conflict_detail = shape
            elif name == actual and {"FOCUSABLE", "FOCUSED", "EDITABLE"} & row["states"]:
                wrong_role = True
        if contribution:
            contribution.observe(rows, name, current)
        if conflict or wrong_role or attempt == (4 if reverse else 24):
            break
        require(unambiguous, reason + "-focus")
        if time.monotonic() >= deadline:
            timed_out = True
            break
        window.key("shift+Tab" if reverse else "Tab", reason + "-focus")
        time.sleep(0.15)
    observation = contribution.detail(timed_out) if contribution else None
    detail = ((conflict_detail or "relation") if conflict else "role" if wrong_role else "focus" if matched else
              "state" if named and contribution else observation or (
                  "name" if other_focus else "state" if named else "control"))
    require(False, reason + "-" + detail)
