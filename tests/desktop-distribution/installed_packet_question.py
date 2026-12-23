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


def answers(rows, roles):
    return [node for node in rows if node["role"] in roles and node["name"] == QUESTION
            and node.get("labelled_by", "") in ("", QUESTION)
            and REQUIRED <= node["states"] and {"FOCUSABLE", "FOCUSED"} & node["states"]]


def reach_answer(window, roles, reason, require):
    # Start at the fact the applicant selected. Follow the actual keyboard
    # path back through Approval. No tab count or position authorizes typing.
    deadline = time.monotonic() + 15
    named = editable = matched = wrong_role = conflict = other_focus = False
    reverse = False
    for attempt in range(25):
        rows = window.snapshot()
        if attempt == 0:
            reverse = any(row["role"] == "check box" and row["name"].startswith("Include ")
                          and {"FOCUSED", "CHECKED"} <= row["states"] for row in rows)
        choices = answers(rows, roles)
        require(len(choices) <= 1, reason + "-duplicate")
        if choices and "FOCUSED" in choices[0]["states"]:
            return window.focused_in_view(QUESTION, roles, reason + "-clipped")
        matched |= bool(choices)
        for row in rows:
            name, label = row["name"], row.get("labelled_by", "")
            if row["role"] in roles:
                named |= name == QUESTION
                editable |= REQUIRED <= row["states"]
                other_focus |= name != QUESTION and REQUIRED | {"FOCUSED"} <= row["states"]
                conflict |= QUESTION in (name, label) and bool(label and name and label != name)
            elif name == QUESTION and {"FOCUSABLE", "FOCUSED", "EDITABLE"} & row["states"]:
                wrong_role = True
        if attempt == (4 if reverse else 24) or time.monotonic() >= deadline:
            break
        window.key("shift+Tab" if reverse else "Tab", reason + "-focus")
        time.sleep(0.15)
    detail = ("relation" if conflict else "role" if wrong_role else "focus" if matched else
              "name" if other_focus else "state" if named else "name" if editable else "control")
    require(False, reason + "-" + detail)
