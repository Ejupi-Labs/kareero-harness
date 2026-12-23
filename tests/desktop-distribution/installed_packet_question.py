"""Follow the keyboard to the exact editable answer before sending any text."""

import time


QUESTION = "Why are you applying?"
REQUIRED = {"VISIBLE", "SENSITIVE", "ENABLED", "EDITABLE"}


def answers(rows, roles):
    return [node for node in rows if node["role"] in roles and node["name"] == QUESTION
            and REQUIRED <= node["states"] and {"FOCUSABLE", "FOCUSED"} & node["states"]]


def reach_answer(window, roles, reason, require):
    # A caption can be exposed before its editable answer. Physical Tab may
    # bring an offscreen field into the tree. Never type into a position.
    deadline = time.monotonic() + 15
    named = editable = matched = False
    for attempt in range(25):
        rows = window.snapshot()
        choices = answers(rows, roles)
        require(len(choices) <= 1, reason + "-duplicate")
        if choices and "FOCUSED" in choices[0]["states"]:
            return window.focused_in_view(QUESTION, roles, reason + "-clipped")
        matched |= bool(choices)
        named |= any(row["name"] == QUESTION for row in rows)
        editable |= any(row["role"] in roles and REQUIRED <= row["states"] for row in rows)
        if attempt == 24 or time.monotonic() >= deadline:
            break
        window.key("Tab", reason + "-focus")
        time.sleep(0.10)
    detail = "focus" if matched else "name" if editable else "state" if named else "control"
    require(False, reason + "-" + detail)
