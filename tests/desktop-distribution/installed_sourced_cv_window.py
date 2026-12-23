"""Read and edit one sourced CV occurrence using the ordinary installed window."""

import re
import time
from uuid import UUID

from installed_desktop_window import (
    BUTTONS, CHECKBOXES, ENTRIES, in_view, input_command, text_values,
)
from installed_inbox_check import CheckFailure, require


ORIGINAL = "I checked 12 deliveries on 8 March 2024."
REVISED = "On 8 March 2024, I checked 12 deliveries."
ACCURACY = "I confirm this wording accurately reflects the confirmed source."
GUIDANCE = "Check reads the latest recorded wording save for this CV. It may concern an earlier revision. Checking is read-only."
REVIEW_READY = "Wording is ready to review. Confirm its accuracy before saving."
SAVE_READY = "CV wording is ready to save."
SETTLED = "The earlier wording was saved. The current CV is revision 3."
VALUES = {"paragraph", "label", "heading", "text", "static", "section-text", "description value", "definition",
          "alert", "status bar"}
AVAILABLE = {"VISIBLE", "ENABLED", "SENSITIVE"}

DIRECT_STEPS = (
    "direct-goal-opened", "direct-publication-selected", "direct-draft-opened", "direct-a2-focused",
    "direct-wording-reviewed", "direct-wording-saved", "direct-wording-reopened", "direct-order-reviewed",
    "direct-order-saved",
)
REOPEN_STEPS = (
    "agent-goal-opened", "agent-publication-selected", "agent-draft-opened", "agent-b2-unchanged",
    "agent-lookup-opened", "agent-lookup-cancelled", "agent-wording-receipt-confirmed", "agent-draft-returned",
)
FAILURES = frozenset({
    "sourced-cv-grant", "sourced-cv-goal", "sourced-cv-shortlist", "sourced-cv-picker", "sourced-cv-open",
    "sourced-cv-draft", "sourced-cv-occurrence-focus", "sourced-cv-paragraph", "sourced-cv-field-focus",
    "sourced-cv-field-input", "sourced-cv-review", "sourced-cv-accuracy", "sourced-cv-wording-save",
    "sourced-cv-wording-return", "sourced-cv-order-move", "sourced-cv-order-save", "sourced-cv-agent",
    "sourced-cv-lookup-scope", "sourced-cv-lookup-return", "sourced-cv-lookup-check", "sourced-cv-receipt",
})


def descendant(owner, node):
    a, b = owner["address"], node["address"]
    return len(a) < len(b) and b[:len(a)] == a


def children(tree, owner):
    return [node for node in tree if descendant(owner, node)]


def names(node, expected):
    return node["name"] == expected if isinstance(expected, str) else expected.fullmatch(node["name"]) is not None


def named_controls(tree, name, roles, enabled=True):
    return [node for node in tree if node["role"] in roles and names(node, name) and "VISIBLE" in node["states"]
            and (not enabled or AVAILABLE <= node["states"])
            and (not enabled or {"FOCUSABLE", "FOCUSED"} & node["states"])
            and (roles != ENTRIES or "EDITABLE" in node["states"])]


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
    return unique(readonly(tree, value, roles), reason)


def compound_value(tree, parts, reason):
    complete = readonly(tree, " ".join(parts))
    if complete:
        value = unique(complete, reason)
        require(all(descendant(value, child) for part in parts for child in readonly(tree, part)), reason)
        return [value]
    nodes = [exact_value(tree, part, reason) for part in parts]
    require([tree.index(node) for node in nodes] == sorted({tree.index(node) for node in nodes}), reason)
    return nodes


def heading_value(tree, heading, value, reason):
    title = exact_value(tree, heading, reason, {"heading"})
    index = tree.index(title)
    area = []
    for node in tree[index + 1:]:
        if node["role"] == "heading" or not node["address"][:len(title["address"]) - 1] == title["address"][:-1]:
            break
        area.append(node)
    return [title, exact_value(area, value, reason)]


def panel(tree, name, reason):
    owner = unique([node for node in tree if node["role"] in {"landmark", "section"}
                    and node["name"] == name and "VISIBLE" in node["states"]], reason)
    rows = children(tree, owner)
    exact_value(rows, name, reason, {"heading"})
    return rows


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


def picker_name(observation, *, agent=False):
    label = ("Publication " if agent else "") + identity(observation)
    return " · ".join(part for part in (observation["title"], observation["organization"], label) if part)


def direct_picker_controls(tree, seed):
    result = []
    for control in named_controls(tree, "Review documents for this vacancy", BUTTONS):
        owner = nearest_item(tree, control)
        if owner is None:
            continue
        context = picker_name(publication(seed, "chosen"))
        rows = children(tree, owner)
        if len(readonly(rows, context)) == 1 or context in text_values(owner):
            result.append(control)
    return result


def opener(fact, paragraph):
    return f"Edit paragraph {paragraph} · {fact['source']}"


def group_label(fact):
    return ORIGINAL + " · " + fact["source"]


def draft_details(tree, seed, order, revision, revised):
    reason = "sourced-cv-draft"
    chosen = publication(seed, "chosen")
    exact_value(tree, "Campaign CV draft", reason, {"heading"})
    title = exact_value(tree, chosen["title"], reason, {"heading"})
    opportunity = f"Goal {seed['goalTitle']} · Opportunity {identity(chosen)}"
    header = exact_value(tree, opportunity, reason)
    revision_pattern = re.compile(rf"Revision {revision} · Local editor · Saved .+")
    revisions = [node for node in tree if node["role"] in VALUES and "VISIBLE" in node["states"]
                 and any(revision_pattern.fullmatch(value) for value in text_values(node))]
    revisions = [row for row in revisions if not any(descendant(parent, row) for parent in revisions)]
    saved = unique(revisions, reason)
    groups = {"title": [title], "identity": [header], "revision": [saved]}
    all_names = []
    previous = -1
    for rank, fact_index in enumerate(order, 1):
        fact = seed["facts"][fact_index]
        owner = unique([node for node in tree if node["role"] == "list item" and node["name"] == f"CV position {rank}"
                        and "VISIBLE" in node["states"]], reason)
        require(tree.index(owner) > previous, reason)
        previous = tree.index(owner)
        rows = children(tree, owner)
        heading = exact_value(rows, group_label(fact), reason, {"heading"})
        source = exact_value(rows, f"Confirmed source · {fact['source']} · Revision {fact['revision']}", reason)
        controls = [node for node in rows if node["role"] in BUTTONS and node["name"].startswith("Edit paragraph ")
                    and "VISIBLE" in node["states"]]
        expected = [opener(fact, number) for number in (1, 2)]
        require([node["name"] for node in controls] == expected, reason)
        paragraphs = [node for node in rows if node["role"] == "paragraph" and "VISIBLE" in node["states"]
                      and text_values(node) & {ORIGINAL, REVISED}]
        words = [ORIGINAL, REVISED if revised and fact_index == 0 else ORIGINAL]
        require(len(paragraphs) == 2 and all(value in text_values(node) for node, value in zip(paragraphs, words)), reason)
        require([rows.index(node) for node in (heading, paragraphs[0], controls[0], paragraphs[1], controls[1], source)]
                == sorted({rows.index(node) for node in (heading, paragraphs[0], controls[0], paragraphs[1], controls[1], source)}), reason)
        groups[f"heading-{fact_index}"] = [heading]
        groups[f"source-{fact_index}"] = [source]
        for number, (paragraph, control) in enumerate(zip(paragraphs, controls), 1):
            groups[f"paragraph-{fact_index}-{number}"] = [paragraph, control]
        all_names.extend(expected)
    actual = [node["name"] for node in tree if node["role"] in BUTTONS and "VISIBLE" in node["states"]
              and node["name"].startswith("Edit paragraph ")]
    require(actual == all_names and len(set(all_names)) == 4, reason)
    return all_names, groups


def focused(tree, selector, reason):
    node = unique(selector(tree), reason)
    require("FOCUSED" in node["states"], reason)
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

    window.scan(collect, lambda: seen == required, reason)


def observe_exact(window, value, reason, roles=VALUES):
    seen = False

    def collect(tree, viewport):
        nonlocal seen
        visible = [node for node in readonly(tree, value, roles) if in_view(node, viewport)
                   and min(node["rect"][2:]) > 1]
        require(len(visible) <= 1, reason)
        seen = bool(visible)

    window.scan(collect, lambda: seen, reason)


def reveal_focused(window, selector, reason):
    seen = False

    def collect(tree, viewport):
        nonlocal seen
        node = focused(tree, selector, reason)
        seen = in_view(node, viewport)

    window.scan(collect, lambda: seen, reason)
    return arrived(window, selector, reason)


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
    chosen = publication(seed, "chosen")
    if phase == "direct":
        verify_shortlist(window, seed)
        reason = "sourced-cv-picker"
        selector = lambda tree: direct_picker_controls(tree, seed)
        observe_exact(window, "Campaign document packet", reason, {"heading"})
        window.wait(lambda tree: len(selector(tree)) == 1, reason)
        window.observe(picker_name(chosen), reason=reason)
        focus_choice(window, selector, reason)
        window.key("Return", reason)
    else:
        reason = "sourced-cv-agent"
        activate(window, "Open agent session", reason)
        activate(window, "Review campaign documents", reason)
        observe_exact(window, "Campaign document packet", reason, {"heading"})
        label = picker_name(chosen, agent=True)
        other = picker_name(publication(seed, "namesake"), agent=True)
        window.wait(lambda tree: len(named_controls(tree, label, BUTTONS)) == 1
                    and len(named_controls(tree, other, BUTTONS)) == 1, reason)
        window.observe(label, other, reason=reason)
        activate(window, label, reason)
    mark(phase + "-publication-selected")
    reason = "sourced-cv-open"
    activate(window, "Prepare a document from confirmed facts", reason)
    activate(window, "Open saved CV draft", reason)
    arrived(window, lambda tree: readonly(tree, "Campaign CV draft", {"heading"}), reason)


def verify_draft(window, seed, order, revision, revised):
    reason = "sourced-cv-draft"
    tree = wait_details(window, lambda rows: draft_details(rows, seed, order, revision, revised), reason)
    return draft_details(tree, seed, order, revision, revised)[0]


def read_draft(window, seed, order, revision, revised, keep_focus=None):
    reason = "sourced-cv-draft"
    read_groups(window, lambda tree: draft_details(tree, seed, order, revision, revised)[1], reason, keep_focus)


def traverse_occurrences(window, names):
    reason = "sourced-cv-occurrence-focus"

    def traverse(sequence, key):
        deadline = time.monotonic() + 18
        index = 0
        for _ in range(50):
            require(time.monotonic() < deadline, reason)
            window.key(key, reason)
            time.sleep(0.07)
            tree = window.snapshot()
            selected = [node for name in names for node in named_controls(tree, name, BUTTONS)
                        if "FOCUSED" in node["states"]]
            if not selected:
                continue
            node = unique(selected, reason)
            require(node["name"] == sequence[index], reason)
            arrived_named(window, sequence[index], BUTTONS, reason)
            index += 1
            if index == len(sequence):
                return
        raise CheckFailure(reason)

    traverse(names, "Tab")
    traverse([names[2], names[1]], "shift+Tab")


def field_details(tree, fact, saved):
    reason = "sourced-cv-paragraph"
    rows = panel(tree, "Edit CV paragraph", reason)
    cue = compound_value(rows, [f"Paragraph 2 · {fact['source']}", f"· Revision {fact['revision']}"], reason)
    source = heading_value(rows, "Confirmed source", ORIGINAL + " " + ORIGINAL, reason)
    origin = exact_value(rows, f"Confirmed fact · {fact['source']} · Revision {fact['revision']} · Source line 3", reason)
    require(rows.index(source[-1]) < rows.index(origin), reason)
    field = unique(named_controls(rows, "Your CV wording", ENTRIES), reason)
    require(field["text"] == saved, reason)
    return {"cue": cue, "source": source + [origin], "original": heading_value(rows, "Original paragraph", ORIGINAL, reason),
            "saved": heading_value(rows, "Current saved wording", saved, reason)}


def field_arrival(window, fact, saved):
    reason = "sourced-cv-field-focus"
    selector = lambda tree: named_controls(tree, "Your CV wording", ENTRIES)
    node = arrived(window, selector, reason)
    tree = window.snapshot()
    require(node["text"] == saved, reason)
    rows = panel(tree, "Edit CV paragraph", reason)
    label = exact_value(rows, "Your CV wording", reason, {"label", "text", "static", "section-text"})
    require(in_view(label, window.client()) and in_view(focused(tree, selector, reason), window.client()), reason)
    read_groups(window, lambda tree: field_details(tree, fact, saved), "sourced-cv-paragraph", selector)
    require(reveal_focused(window, selector, reason)["text"] == saved, reason)


def review_details(tree, fact, checked):
    reason = "sourced-cv-review"
    rows = panel(tree, "Review CV wording", reason)
    accuracy = unique(named_controls(rows, ACCURACY, CHECKBOXES), reason)
    save = unique(named_controls(rows, "Save CV wording", BUTTONS, enabled=False), reason)
    require(("CHECKED" in accuracy["states"]) == checked and (AVAILABLE <= save["states"]) == checked, reason)
    return {"context": [exact_value(rows, f"Paragraph 2 · {fact['source']}", reason)],
            "proposal": heading_value(rows, "Proposed wording", REVISED, reason),
            "instruction": [exact_value(rows, SAVE_READY if checked else REVIEW_READY, reason)]}


def grant(seed, seconds):
    require(type(seed["validUntil"]) is int and seed["validUntil"] > time.time() + seconds, "sourced-cv-grant")


def prepare(window, seed_receipt, mark):
    seed = seed_receipt
    grant(seed, 386)
    enter(window, seed, "direct", mark)
    facts = seed["facts"]
    names = verify_draft(window, seed, (0, 1), 1, False)
    draft_heading = lambda tree: readonly(tree, "Campaign CV draft", {"heading"})
    read_draft(window, seed, (0, 1), 1, False, draft_heading)
    reveal_focused(window, draft_heading, "sourced-cv-draft")
    mark("direct-draft-opened")
    traverse_occurrences(window, names)
    window.key("Return", "sourced-cv-occurrence-focus")
    field_arrival(window, facts[0], ORIGINAL)
    mark("direct-a2-focused")

    reason = "sourced-cv-field-input"
    window.key("ctrl+a", reason)
    window.active()
    input_command("xdotool", "type", "--clearmodifiers", "--delay", "8", REVISED, reason=reason)
    window.wait(lambda tree: any(node["text"] == REVISED and "FOCUSED" in node["states"]
                for node in named_controls(tree, "Your CV wording", ENTRIES)), reason)
    activate(window, "Review wording", "sourced-cv-review")
    review_heading = lambda tree: readonly(tree, "Review CV wording", {"heading"})
    arrived(window, review_heading, "sourced-cv-review")
    read_groups(window, lambda tree: review_details(tree, facts[0], False), "sourced-cv-review", review_heading)
    reveal_focused(window, review_heading, "sourced-cv-review")
    reason = "sourced-cv-accuracy"
    window.key("Tab", reason)
    checkbox = arrived_named(window, ACCURACY, CHECKBOXES, reason)
    require("CHECKED" not in checkbox["states"], reason)
    review_details(window.snapshot(), facts[0], False)
    window.key("Tab", reason)
    disabled_save = arrived(window, lambda tree: named_controls(tree, "Save CV wording", BUTTONS, enabled=False), reason)
    require(not AVAILABLE <= disabled_save["states"], reason)
    window.key("shift+Tab", reason)
    require("CHECKED" not in arrived_named(window, ACCURACY, CHECKBOXES, reason)["states"], reason)
    window.key("space", reason)
    wait_details(window, lambda tree: review_details(tree, facts[0], True), reason)
    require("CHECKED" in arrived_named(window, ACCURACY, CHECKBOXES, reason)["states"], reason)
    window.key("Tab", reason)
    arrived_named(window, "Save CV wording", BUTTONS, reason)
    window.key("shift+Tab", reason)
    require("CHECKED" in arrived_named(window, ACCURACY, CHECKBOXES, reason)["states"], reason)
    window.key("Tab", reason)
    arrived_named(window, "Save CV wording", BUTTONS, reason)
    review_details(window.snapshot(), facts[0], True)
    mark("direct-wording-reviewed")
    grant(seed, 1)
    reason = "sourced-cv-wording-save"
    window.key("Return", reason)
    arrived_named(window, names[1], BUTTONS, reason)
    verify_draft(window, seed, (0, 1), 2, True)
    def save_visible(tree):
        control = focused(tree, lambda rows: named_controls(rows, names[1], BUTTONS), reason)
        owner = nearest_item(tree, control)
        require(owner is not None, reason)
        matching = [node for node in children(tree, owner) if node["role"] in VALUES and in_view(node, window.client())
                    and any(re.fullmatch(r"CV wording saved in revision 2\. Local editor · .+", value) for value in text_values(node))]
        return bool(matching)

    window.wait(save_visible, reason)
    mark("direct-wording-saved")

    reason = "sourced-cv-wording-return"
    arrived_named(window, names[1], BUTTONS, reason)
    window.key("Return", reason)
    field_arrival(window, facts[0], REVISED)
    activate(window, "Cancel edit", reason)
    arrived_named(window, names[1], BUTTONS, reason)
    verify_draft(window, seed, (0, 1), 2, True)
    mark("direct-wording-reopened")

    reason = "sourced-cv-order-move"
    activate(window, "Move down " + group_label(facts[0]), reason)
    verify_draft(window, seed, (1, 0), 2, True)
    observe_exact(window, group_label(facts[0]) + " moved to position 2 of 2. Unsaved order.", reason)
    read_draft(window, seed, (1, 0), 2, True)
    focus_named(window, "Save order", BUTTONS, reason)
    draft_details(window.snapshot(), seed, (1, 0), 2, True)
    mark("direct-order-reviewed")
    grant(seed, 1)
    reason = "sourced-cv-order-save"
    window.key("Return", reason)
    verify_draft(window, seed, (1, 0), 3, True)
    observe_exact(window, "Saved revision 3.", reason)
    save = unique(named_controls(window.snapshot(), "Save order", BUTTONS, enabled=False), reason)
    require(not AVAILABLE <= save["states"], reason)
    read_draft(window, seed, (1, 0), 3, True)
    mark("direct-order-saved")


def lookup_details(tree, seed, reason="sourced-cv-lookup-scope"):
    rows = panel(tree, "CV wording save", reason)
    chosen = publication(seed, "chosen")
    parts = [chosen["title"], "Publication: " + identity(chosen), "Opened at CV revision 3.", GUIDANCE]
    scope = compound_value(rows, parts, reason)
    forbidden = {"Review wording", "Undo wording change", "Restore original wording", "Save CV wording",
                 "Continue this save", "Reapply to current revision", "Open saved wording"}
    require(not any("VISIBLE" in node["states"] and (node["name"] in forbidden or node["role"] in CHECKBOXES
                or "EDITABLE" in node["states"] or any(fact["source"] in value for fact in seed["facts"]
                for value in text_values(node)) or REVISED in text_values(node)) for node in rows), reason)
    unique(named_controls(rows, "Back to CV draft", BUTTONS), reason)
    check = unique(named_controls(rows, "Check this save", BUTTONS), reason)
    return {"scope": scope + [check]}


def lookup_arrival(window, seed):
    reason = "sourced-cv-lookup-scope"
    arrived_named(window, "Check this save", BUTTONS, reason)
    tree = window.snapshot()
    groups = lookup_details(tree, seed)
    require(all(in_view(node, window.client()) for node in groups["scope"]), reason)


def receipt_details(tree, seed, operation):
    reason = "sourced-cv-receipt"
    rows = panel(tree, "CV wording save", reason)
    fact = seed["facts"][0]
    origin = exact_value(rows, f"Confirmed fact · {fact['source']} · Revision {fact['revision']} · Source line 3", reason)
    source = heading_value(rows, "Confirmed source", ORIGINAL + " " + ORIGINAL, reason)
    require(rows.index(source[-1]) < rows.index(origin), reason)
    forbidden = {"Save CV wording", "Continue this save", "Reapply to current revision", "Review wording"}
    require(not any("VISIBLE" in node["states"] and (node["name"] in forbidden or "EDITABLE" in node["states"])
                for node in rows), reason)
    return {
        "settlement": [exact_value(rows, SETTLED, reason)],
        "occurrence": compound_value(rows, [f"Paragraph 2 · {fact['source']}", f"· Revision {fact['revision']}"], reason),
        "reference": [exact_value(rows, f"Wording save · Revision 2 · {operation}", reason)],
        "saved": heading_value(rows, "Wording from this save", REVISED, reason),
        "current": heading_value(rows, "Current saved wording · Revision 3", REVISED, reason),
        "before": heading_value(rows, "Wording before this save", ORIGINAL, reason),
        "source": source + [origin],
        "original": heading_value(rows, "Original paragraph", ORIGINAL, reason),
    }


def valid_operation(value):
    try:
        return isinstance(value, str) and str(UUID(value)) == value
    except ValueError:
        return False


def reopen(window, seed_receipt, direct, mark):
    seed = seed_receipt
    grant(seed, 172)
    require(valid_operation(direct.wording_operation) and valid_operation(direct.current_operation)
            and direct.wording_operation != direct.current_operation, "sourced-cv-receipt")
    enter(window, seed, "agent", mark)
    names = verify_draft(window, seed, (1, 0), 3, True)
    draft_heading = lambda tree: readonly(tree, "Campaign CV draft", {"heading"})
    read_draft(window, seed, (1, 0), 3, True, draft_heading)
    reveal_focused(window, draft_heading, "sourced-cv-draft")
    mark("agent-draft-opened")
    reason = "sourced-cv-wording-return"
    activate(window, names[1], reason)
    field_arrival(window, seed["facts"][1], ORIGINAL)
    activate(window, "Cancel edit", reason)
    arrived_named(window, names[1], BUTTONS, reason)
    verify_draft(window, seed, (1, 0), 3, True)
    mark("agent-b2-unchanged")

    activate(window, "Check saved CV wording", "sourced-cv-lookup-scope")
    lookup_arrival(window, seed)
    mark("agent-lookup-opened")
    reason = "sourced-cv-lookup-return"
    activate(window, "Back to CV draft", reason, reverse=True)
    arrived_named(window, "Check saved CV wording", BUTTONS, reason)
    verify_draft(window, seed, (1, 0), 3, True)
    mark("agent-lookup-cancelled")
    window.key("Return", "sourced-cv-lookup-scope")
    lookup_arrival(window, seed)
    grant(seed, 1)
    reason = "sourced-cv-lookup-check"
    window.key("Return", reason)
    tree = window.wait(lambda rows: len(named_controls(rows, "Check this save", BUTTONS, enabled=False)) == 1,
                       reason, seconds=3)
    rows = panel(tree, "CV wording save", reason)
    check = unique(named_controls(rows, "Check this save", BUTTONS, enabled=False), reason)
    pending = not AVAILABLE <= check["states"]
    if pending:
        require("FOCUSED" in check["states"] and in_view(check, window.client()), reason)
    # A fast reply may settle before the first accessibility observation.
    # Do not delay it, alter native storage or perform a second check.
    details = lambda tree: receipt_details(tree, seed, direct.wording_operation)
    wait_details(window, details, "sourced-cv-receipt")
    focus_check = lambda tree: named_controls(tree, "Check this save", BUTTONS, enabled=False)
    read_groups(window, details, "sourced-cv-receipt", focus_check)
    mark("agent-wording-receipt-confirmed")
    reason = "sourced-cv-lookup-return"
    activate(window, "Back to CV draft", reason, reverse=True)
    arrived_named(window, "Check saved CV wording", BUTTONS, reason)
    verify_draft(window, seed, (1, 0), 3, True)
    read_draft(window, seed, (1, 0), 3, True)
    mark("agent-draft-returned")
    return pending
