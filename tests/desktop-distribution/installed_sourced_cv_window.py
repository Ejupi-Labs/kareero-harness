"""Use the installed Direct editor for one order save and a cold read."""

import re
import time

from installed_desktop_window import BUTTONS, in_view, text_values
from installed_desktop_package import CheckFailure, require

BEFORE = (0, 1, 2, 3)
AFTER = (1, 0, 2, 3)
HEADING = "Campaign CV draft"
SAVE = "Save order"
UNDO = "Undo move"
CHECK = "Check saved CV wording"
RESTORE = "Restore previous order"
HISTORY = "Review CV saves"
SAVED = "Saved revision 2."
ORIGINAL = "I checked 12 deliveries on 8 March 2024."
VALUES = {"paragraph", "label", "heading", "text", "static", "section-text", "description value", "definition",
          "alert", "status bar"}
AVAILABLE = {"VISIBLE", "ENABLED", "SENSITIVE"}


def descendant(owner, node):
    a, b = owner["address"], node["address"]
    return len(a) < len(b) and b[:len(a)] == a


def children(tree, owner):
    return [node for node in tree if descendant(owner, node)]


def named_controls(tree, name, roles, enabled=True):
    return [node for node in tree if node["role"] in roles and node["name"] == name
            and "VISIBLE" in node["states"] and (not enabled or AVAILABLE <= node["states"])
            and (not enabled or {"FOCUSABLE", "FOCUSED"} & node["states"])]


def unique(nodes, reason):
    require(len(nodes) == 1, reason)
    return nodes[0]


def readonly(tree, value, roles=VALUES):
    candidates = [node for node in tree if node["role"] in roles and "VISIBLE" in node["states"]
                  and value in text_values(node) and "EDITABLE" not in node["states"]
                  and not any("EDITABLE" in parent["states"] and descendant(parent, node) for parent in tree)]
    # WebKit can expose a paragraph and its identical text child. They are
    # one value only if the accessibility tree proves the ancestry.
    return [node for node in candidates if not any(descendant(parent, node) for parent in candidates)]


def exact_value(tree, value, reason, roles=VALUES):
    row = unique(readonly(tree, value, roles), reason)
    require(text_values(row) == {value}, reason)
    return row


def nearest_item(tree, control):
    owners = [node for node in tree if node["role"] == "list item" and descendant(node, control)]
    return max(owners, key=lambda node: len(node["address"])) if owners else None


def publication(seed, key):
    return seed[key]["observation"]


def identity(observation):
    item = observation["identity"]
    return " / ".join(item[key] for key in ("authority", "tenant", "postingId"))


def shortlist_controls(tree, seed, key):
    observation = publication(seed, key)
    context = " · ".join((seed["goalTitle"], observation["organization"] or "Employer unknown", observation["sourceUrl"]))
    result = []
    for control in named_controls(tree, "Prepare application", BUTTONS):
        owner = nearest_item(tree, control)
        if owner is None:
            continue
        rows = children(tree, owner)
        if (len(readonly(rows, observation["title"], {"heading"})) == 1
                and len(readonly(rows, context)) == 1):
            result.append(control)
    return result


def picker_name(observation):
    return " · ".join(part for part in (observation["title"], observation["organization"], identity(observation)) if part)


def direct_picker_controls(tree, seed):
    reason = "sourced-cv-picker"
    control = unique(named_controls(tree, "Review documents for this vacancy", BUTTONS), reason)
    owner = nearest_item(tree, control)
    require(owner is not None, reason)
    context = picker_name(publication(seed, "chosen"))
    # A native marker and embedded action belong to this exact item.
    branch = children(tree, owner)
    require(branch and branch[-1] is control and text_values(control) == {control["name"]}, reason)
    require([row["address"] for row in branch] == [owner["address"] + (i,) for i in range(len(branch))]
            and all("VISIBLE" in row["states"] and "EDITABLE" not in row["states"]
                    for row in [owner, *branch]), reason)
    prefix = branch[:-1]
    require(not any({"FOCUSABLE", "FOCUSED"} & row["states"] for row in prefix), reason)
    marker = bool(prefix and prefix[0]["role"] == "text" and text_values(prefix[0]) == {"•"})
    caption = prefix[1:] if marker else prefix
    if caption:
        require(len(caption) == 1 and caption[0]["role"] in VALUES
                and text_values(caption[0]) == {context}, reason)
    projected = text_values(owner)
    require(projected or caption, reason)
    for value in projected:
        if value.startswith("\ufffc"):
            require(marker, reason)
            value = value[1:].lstrip()
        elif value.startswith("•"):
            value = value[1:].lstrip()
        require(value.removesuffix("\ufffc").rstrip() == context, reason)
    return [control]


def opener(fact, paragraph):
    return f"Edit paragraph {paragraph} · {group_label(fact)}"


def group_label(fact):
    return ORIGINAL + " · " + fact["source"]


def draft_details(tree, seed, order, revision):
    reason = "sourced-cv-draft"
    chosen = publication(seed, "chosen")
    draft = exact_value(tree, HEADING, reason, {"heading"})
    title = exact_value(tree, chosen["title"], reason, {"heading"})
    opportunity = f"Goal {seed['goalTitle']} · Opportunity {identity(chosen)}"
    header = exact_value(tree, opportunity, reason)
    revision_pattern = re.compile(rf"Revision {revision} · Local editor · Saved .+")
    revisions = [node for node in tree if node["role"] in VALUES and "VISIBLE" in node["states"]
                 and any(revision_pattern.fullmatch(value) for value in text_values(node))]
    revisions = [row for row in revisions if not any(descendant(parent, row) for parent in revisions)]
    saved = unique(revisions, reason)
    require(len(text_values(saved)) == 1 and "EDITABLE" not in saved["states"], reason)
    groups = {"draft": [draft], "title": [title], "identity": [header], "revision": [saved]}
    require(len(seed["facts"]) == 4 and len(set(f["source"] for f in seed["facts"])) == 4, reason)
    # This release has an ordinary ordered list, with no synthetic position names.
    # Bind the actual list through its first occurrence, then check every direct item.
    first = unique(named_controls(tree, opener(seed["facts"][order[0]], 1), BUTTONS), reason)
    item = nearest_item(tree, first)
    require(item is not None, reason)
    parent = unique([row for row in tree if row["address"] == item["address"][:-1]
                     and row["role"] == "list" and "VISIBLE" in row["states"]], reason)
    items = [row for row in children(tree, parent) if row["role"] == "list item"]
    require(len(items) == 4 and all("VISIBLE" in item["states"] and
            item["address"] == parent["address"] + (i,) for i, item in enumerate(items)), reason)
    all_names = []
    for owner, fact_index in zip(items, order):
        fact = seed["facts"][fact_index]
        rows = children(tree, owner)
        heading = exact_value(rows, group_label(fact), reason, {"heading"})
        source = exact_value(rows, f"Confirmed source · {fact['source']} · Revision {fact['revision']}", reason)
        controls = [node for node in rows if node["role"] in BUTTONS and node["name"].startswith("Edit paragraph ")
                    and "VISIBLE" in node["states"]]
        expected = [opener(fact, number) for number in (1, 2)]
        require([node["name"] for node in controls] == expected, reason)
        paragraphs = [node for node in rows[:rows.index(source)] if node["role"] == "paragraph"
                      and "VISIBLE" in node["states"]]
        require(len(paragraphs) == 2 and all(text_values(node) == {ORIGINAL} and
                "EDITABLE" not in node["states"] for node in paragraphs), reason)
        sequence = [rows.index(node) for node in (heading, paragraphs[0], controls[0],
                                                   paragraphs[1], controls[1], source)]
        require(sequence == sorted(set(sequence)), reason)
        groups[f"heading-{fact_index}"] = [heading]
        groups[f"source-{fact_index}"] = [source]
        for number, (paragraph, control) in enumerate(zip(paragraphs, controls), 1):
            groups[f"paragraph-{fact_index}-{number}"] = [paragraph, control]
        all_names.extend(expected)
    actual = [node["name"] for node in tree if node["role"] in BUTTONS and "VISIBLE" in node["states"]
              and node["name"].startswith("Edit paragraph ")]
    require(actual == all_names and len(set(all_names)) == 8, reason)
    return groups


def focused(tree, selector, reason):
    node = unique(selector(tree), reason)
    require("FOCUSED" in node["states"] and "EDITABLE" not in node["states"], reason)
    for row in tree:
        if row is not node and "FOCUSED" in row["states"]:
            require(row["role"] in ("document web", "scroll pane") and
                    "EDITABLE" not in row["states"] and descendant(row, node), reason)
    return node


def focus_choice(window, selector, reason, reverse=False):
    deadline = time.monotonic() + 20
    for _ in range(75):
        require(time.monotonic() < deadline, reason)
        choices = selector(window.snapshot())
        require(len(choices) <= 1, reason)
        if choices and "FOCUSED" in choices[0]["states"]:
            return arrived(window, selector, reason)
        window.key("shift+Tab" if reverse else "Tab", reason)
        time.sleep(0.06)
    raise CheckFailure(reason)


def focus_named(window, name, roles, reason, reverse=False):
    return focus_choice(window, lambda tree: named_controls(tree, name, roles), reason, reverse)


def arrived(window, selector, reason):
    def visible(tree):
        choices = selector(tree)
        require(len(choices) <= 1, reason)
        return bool(choices and "FOCUSED" in choices[0]["states"] and in_view(choices[0], window.client()))

    tree = window.wait(visible, reason, seconds=3)
    return focused(tree, selector, reason)


def arrived_named(window, name, roles, reason):
    return arrived(window, lambda tree: named_controls(tree, name, roles), reason)


def activate(window, name, reason, reverse=False):
    focus_named(window, name, BUTTONS, reason, reverse)
    window.key("Return", reason)


def scan(window, collect, done, reason):
    # The general installed reader uses a wheel. Stay on the ordinary keyboard
    # path here. Four Down keys leave overlapping views even at enlarged text.
    deadline = time.monotonic() + 24
    for step in range(58):
        require(time.monotonic() < deadline, reason)
        tree = window.snapshot()
        require(tree and not any({"FOCUSED", "EDITABLE"} <= row["states"] for row in tree), reason)
        collect(tree, window.client())
        if done():
            return
        if step == 0:
            window.key("Home", reason)
        elif step < 57:
            for _ in range(4):
                window.key("Down", reason)
        time.sleep(0.13)
    raise CheckFailure(reason)


def wait_details(window, details, reason):
    def complete(tree):
        try:
            details(tree)
            return True
        except CheckFailure:
            return False
    return window.wait(complete, reason)


def read_groups(window, details, reason, keep_focus=None):
    seen = set()
    initial = wait_details(window, details, reason)
    required = set(details(initial))
    require(bool(required), reason)

    def collect(tree, viewport):
        if keep_focus is not None:
            focused(tree, keep_focus, reason)
        groups = details(tree)
        require(set(groups) == required, reason)
        seen.update(key for key, rows in groups.items() if rows and all(in_view(node, viewport) for node in rows))

    scan(window, collect, lambda: seen == required, reason)


def observe_exact(window, value, reason, roles=VALUES):
    seen = False

    def collect(tree, viewport):
        nonlocal seen
        visible = [node for node in readonly(tree, value, roles) if in_view(node, viewport)
                   and min(node["rect"][2:]) > 1]
        require(len(visible) <= 1, reason)
        seen = bool(visible)

    scan(window, collect, lambda: seen, reason)


def verify_shortlist(window, seed):
    reason = "sourced-cv-shortlist"
    chosen_selector = lambda tree: shortlist_controls(tree, seed, "chosen")

    def details(tree):
        all_actions = named_controls(tree, "Prepare application", BUTTONS)
        selected = unique(chosen_selector(tree), reason)
        other = unique(shortlist_controls(tree, seed, "namesake"), reason)
        require(len(all_actions) == 2 and selected != other, reason)
        result = {}
        for key, control in (("chosen", selected), ("namesake", other)):
            observation = publication(seed, key)
            rows = children(tree, nearest_item(tree, control))
            title = exact_value(rows, observation["title"], reason, {"heading"})
            context = " · ".join((seed["goalTitle"], observation["organization"] or "Employer unknown", observation["sourceUrl"]))
            result[key + "-title"] = [title]
            result[key + "-publication"] = [exact_value(rows, context, reason)]
        return result

    observe_exact(window, "Campaign shortlist", reason, {"heading"})
    read_groups(window, details, reason)
    focus_choice(window, chosen_selector, reason)
    # Revalidate both rows from the same observation immediately before the key.
    tree = window.snapshot()
    details(tree)
    require(in_view(focused(tree, chosen_selector, reason), window.client()), reason)
    window.key("Return", reason)


def enter(window, seed, phase, mark):
    reason = "sourced-cv-goal"
    activate(window, f"Open goal, {seed['goalTitle']}, Most recent goal", reason)
    observe_exact(window, seed["goalTitle"], reason, {"heading"})
    window.wait(lambda tree: len(named_controls(tree, "Back to Today", BUTTONS)) == 1, reason)
    mark(phase + "-goal-opened")
    verify_shortlist(window, seed)
    reason = "sourced-cv-picker"
    selector = lambda tree: direct_picker_controls(tree, seed)
    observe_exact(window, "Campaign document packet", reason, {"heading"})
    window.wait(lambda tree: bool(named_controls(tree, "Review documents for this vacancy", BUTTONS)), reason)
    def publication_line(tree):
        owner = nearest_item(tree, selector(tree)[0])
        return {"chosen": readonly(children(tree, owner), picker_name(publication(seed, "chosen"))) or [owner]}

    read_groups(window, publication_line, reason)
    focus_choice(window, selector, reason)
    tree = window.snapshot()
    control = focused(tree, selector, reason)
    require(in_view(control, window.client()), reason)
    window.key("Return", reason)
    mark(phase + "-publication-selected")
    reason = "sourced-cv-open"
    activate(window, "Prepare a document from confirmed facts", reason)
    activate(window, "Open saved CV draft", reason)
    arrived(window, lambda tree: readonly(tree, HEADING, {"heading"}), reason)


def grant(seed, seconds):
    require(type(seed["validUntil"]) is int and seed["validUntil"] > time.time() + seconds, "sourced-cv-grant")


def open_draft(window, seed, phase, mark, order, revision):
    enter(window, seed, phase, mark)
    read_groups(window, lambda tree: draft_details(tree, seed, order, revision), "sourced-cv-draft",
                lambda tree: readonly(tree, HEADING, {"heading"}))
    mark(phase + "-draft-opened")


def action_row(tree, names, disabled, reason):
    actions = {}
    last = -1
    for name in names:
        action = unique(named_controls(tree, name, BUTTONS, enabled=False), reason)
        index = tree.index(action)
        require(index > last and "EDITABLE" not in action["states"], reason)
        last = index
        if name in disabled:
            require(not ({"ENABLED", "SENSITIVE"} & action["states"]), reason)
        else:
            require(AVAILABLE <= action["states"] and {"FOCUSABLE", "FOCUSED"} & action["states"], reason)
        actions[name] = action
    return actions


def before_save(tree, viewport, seed):
    reason = "sourced-cv-order-save"
    draft_details(tree, seed, AFTER, 1)
    heading = exact_value(tree, HEADING, reason, {"heading"})
    rect = heading["rect"]
    require(viewport[2:] == (960, 480) and rect and min(rect[2:]) > 0
            and viewport[1] - 20000 < rect[1] and rect[1] + rect[3] <= viewport[1],
            "sourced-cv-order-viewport")
    actions = action_row(tree, (UNDO, SAVE, CHECK), (), reason)
    require(not named_controls(tree, RESTORE, BUTTONS, enabled=False), reason)
    control = focused(tree, lambda rows: [actions[SAVE]], reason)
    require(in_view(control, viewport), reason)


def settled(tree, viewport, seed):
    reason = "sourced-cv-order-cue"
    groups = draft_details(tree, seed, AFTER, 2)
    actions = action_row(tree, (UNDO, SAVE, RESTORE, CHECK, HISTORY), (UNDO, SAVE), reason)
    focused(tree, lambda rows: [actions[CHECK]], reason)
    require(not any("Saving order…" in text_values(row) for row in tree), reason)
    # A title result and a shared status can repeat the receipt. Only the
    # paragraph between the final section and Undo is the local outcome.
    start = tree.index(groups["source-3"][0])
    stop = tree.index(actions[UNDO])
    cue = exact_value(tree[start + 1:stop], SAVED, reason, {"paragraph"})
    require(viewport[2:] == (960, 480) and all(in_view(node, viewport) for node in
            (cue, actions[UNDO], actions[SAVE], actions[RESTORE], actions[CHECK])), reason)


def return_to_check(window, seed, sampler):
    reason = "sourced-cv-order-return"
    for key, name in (("shift+Tab", RESTORE), ("Tab", CHECK), ("Tab", HISTORY), ("shift+Tab", CHECK)):
        window.key(key, reason)
        arrived_named(window, name, BUTTONS, reason)
    settled(window.snapshot(), window.client(), seed)
    sampler.returned(window)


def prepare(window, seed, mark, sampler):
    receipt = seed.receipt
    grant(receipt, 386)
    open_draft(window, receipt, "direct", mark, BEFORE, 1)
    reason = "sourced-cv-order-move"
    label = group_label(receipt["facts"][0])
    move = "Move down " + label
    focus_named(window, move, BUTTONS, reason)
    tree = window.snapshot()
    draft_details(tree, receipt, BEFORE, 1)
    control = focused(tree, lambda rows: named_controls(rows, move, BUTTONS), reason)
    first = unique(named_controls(tree, opener(receipt["facts"][0], 1), BUTTONS), reason)
    require(nearest_item(tree, control) is nearest_item(tree, first) and in_view(control, window.client()), reason)
    window.key("Return", reason)
    notice = label + " moved to position 2 of 4. Unsaved order."
    observe_exact(window, notice, reason)
    focus_named(window, SAVE, BUTTONS, reason)
    tree = window.snapshot()
    before_save(tree, window.client(), receipt)
    require(readonly(tree, notice), reason)
    mark("direct-order-reviewed")
    grant(receipt, 1)
    sampler.save(window)
    settled(window.snapshot(), window.client(), receipt)
    mark("direct-order-saved")
    return_to_check(window, receipt, sampler)
    grant(receipt, 1)
    mark("direct-check-returned")


def reopen(window, seed, mark):
    grant(seed.receipt, 172)
    open_draft(window, seed.receipt, "cold", mark, AFTER, 2)
    grant(seed.receipt, 1)
