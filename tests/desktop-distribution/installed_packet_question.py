"""Follow the keyboard to the exact editable answer before sending any text."""

import time


QUESTION = "Why are you applying?"
REQUIRED = {"VISIBLE", "SENSITIVE", "ENABLED", "EDITABLE"}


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


def owns_keyboard(rows, target):
    focused = [row for row in rows if {"FOCUSED", "FOCUSABLE"} <= row["states"]]
    return len(focused) == 1 and focused[0] is target


def answers(rows, roles):
    return field_choices(rows, QUESTION, roles)


def field_reason(reason):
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


def reach_field(window, name, roles, reason, require, return_from_fact=False):
    # Follow the keyboard from the current real focus. A target may be absent
    # or offscreen until ordinary Tab navigation reaches it.
    deadline = time.monotonic() + 28
    named = matched = wrong_role = conflict = other_focus = False
    reverse = False
    for attempt in range(25):
        rows = window.snapshot()
        if attempt == 0 and return_from_fact:
            reverse = any(row["role"] == "check box" and row["name"].startswith("Include ")
                          and row.get("labelled_by") == row["name"]
                          and {"FOCUSED", "CHECKED"} <= row["states"] for row in rows)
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
                conflict |= name in (actual, label) and (actual != label) and bool(
                    {"FOCUSED", "FOCUSABLE", "EDITABLE"} & row["states"] or row["role"] == "check box")
            elif name == actual and {"FOCUSABLE", "FOCUSED", "EDITABLE"} & row["states"]:
                wrong_role = True
        if conflict or wrong_role or attempt == (4 if reverse else 24) or time.monotonic() >= deadline:
            break
        window.key("shift+Tab" if reverse else "Tab", reason + "-focus")
        time.sleep(0.15)
    detail = ("relation" if conflict else "role" if wrong_role else "focus" if matched else
              "name" if other_focus else "state" if named else "control")
    require(False, reason + "-" + detail)
