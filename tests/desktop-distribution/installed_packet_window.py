"""Physical input and bounded accessibility observation of an installed local packet."""

from contextlib import contextmanager
import os
from pathlib import Path
import re
import signal
import subprocess
import time
from installed_packet_question import QUESTION, answers, field_candidates, field_choices, field_reason, focused_control, form_name, owns_keyboard, reach_answer, reach_field
from installed_form_reader import HISTORY_DIAGNOSTIC, HISTORY_FAULTS, form_observation, fresh_snapshot, tree_index
from installed_first_fact import first_fact as exercise_first_fact, observe_document_pair, require_return_evidence

import pyatspi
from gi.repository import GLib

from installed_packet_check import (
    ADDRESS, CONTRIBUTION, EMPLOYER, EXCERPT, GOAL, MOTIVATION, SOURCE, TITLE,
    CheckFailure, MANUAL_LISTING_BINDING_DETAILS, require, sha,
)


BUTTONS = ("push button", "button")
ENTRIES = ("entry", "text")
SELECTS = ("combo box", "list box")
DISCLOSURES = BUTTONS + ("toggle button", "disclosure triangle", "summary", "section", "details")
CHECKBOXES = ("check box",)
VISIBLE_TEXT_ROLES = {
    "paragraph", "label", "heading", "text", "static", "status bar", "alert",
    "button", "push button", "entry", "check box", "list item", "description term",
    "description value", "section-text", "combo box", "toggle button",
}
STATES = ("FOCUSED", "FOCUSABLE", "SHOWING", "VISIBLE", "SENSITIVE", "ENABLED",
          "CHECKED", "EDITABLE", "SELECTED", "EXPANDED", "COLLAPSED")
STAMP = r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?(?:Z|\+00:00)"
LISTING_ID = r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
DOCUMENT_MARKS = {"cv-contribution", "letter-motivation", "letter-contribution"}
ACCESS_ERRORS = (GLib.Error, RuntimeError, AttributeError, NotImplementedError, ValueError, OSError)


def input_command(*argv, reason="control-unavailable"):
    try:
        return subprocess.run(argv, capture_output=True, check=True, timeout=8).stdout.decode(errors="replace")
    except (OSError, subprocess.SubprocessError):
        raise CheckFailure(reason) from None


def normalize(text):
    return " ".join(text.split())


def process_start(pid):
    return (Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()[19]


def belongs(pid, owner):
    for _ in range(32):
        if pid == owner:
            return True
        if pid <= 1:
            return False
        try:
            pid = int((Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            return False
    return False


def owned_descendants(owner):
    observed = set()
    for path in Path("/proc").iterdir():
        if not path.name.isdigit():
            continue
        try:
            pid = int(path.name)
            if path.stat().st_uid == os.geteuid() and belongs(pid, owner):
                observed.add((pid, process_start(pid)))
        except (OSError, ValueError, IndexError):
            continue
    return observed


def descendants_gone(observed):
    for pid, generation in observed:
        try:
            if process_start(pid) == generation:
                return False
        except FileNotFoundError:
            pass
    return True


def get_text(node):
    try:
        text = node.queryText()
        return normalize(text.getText(0, min(text.characterCount, 14000)))
    except ACCESS_ERRORS:
        return ""


def related_text(node, depth=0):
    if depth > 3:
        return ""
    values = [node.name or "", get_text(node)]
    for index in range(min(node.childCount, 16)):
        values.append(related_text(node.getChildAtIndex(index), depth + 1))
    return normalize(" ".join(dict.fromkeys(value for value in values if value)))


def relations(node, kind):
    values = []
    try:
        for relation in node.getRelationSet():
            if relation.getRelationType() != kind:
                continue
            for index in range(min(relation.getNTargets(), 12)):
                target = relation.getTarget(index)
                values.append(related_text(target))
    except ACCESS_ERRORS:
        pass
    return normalize(" ".join(values))


def selection_text(node, depth=0):
    if depth > 3:
        return set()
    selected = set()
    try:
        if node.getState().contains(pyatspi.STATE_SELECTED):
            value = normalize(node.name or get_text(node))
            if value:
                selected.add(value)
        selection = node.querySelection()
        for index in range(min(selection.nSelectedChildren, 12)):
            child = selection.getSelectedChild(index)
            value = normalize(child.name or get_text(child))
            if value:
                selected.add(value)
    except ACCESS_ERRORS:
        pass
    try:
        for index in range(min(node.childCount, 16)):
            selected.update(selection_text(node.getChildAtIndex(index), depth + 1))
    except ACCESS_ERRORS:
        pass
    return selected


def describe(node):
    role = node.getRoleName()
    name = form_name(node, role, ENTRIES + CHECKBOXES)
    state = node.getState()
    if role == "section" and node.childCount == 0:
        role = "section-text"
    result = {"name": normalize(name), "role": role,
              "text": get_text(node), "states": {name for name in STATES
                if getattr(pyatspi, "STATE_" + name, None) is not None
                and state.contains(getattr(pyatspi, "STATE_" + name))}}
    result["selected"] = selection_text(node) if role in SELECTS else ()
    if role in ENTRIES and "EDITABLE" in result["states"]:
        result["labelled_by"] = relations(node, pyatspi.RELATION_LABELLED_BY)
        result["name"] = result["name"] or result["labelled_by"]
    elif not result["name"] and role in BUTTONS + ENTRIES + CHECKBOXES + SELECTS:
        result["name"] = relations(node, pyatspi.RELATION_LABELLED_BY)
    if result["role"] in VISIBLE_TEXT_ROLES or result["role"] in DISCLOSURES or "FOCUSED" in result["states"]:
        try:
            rect = node.queryComponent().getExtents(pyatspi.DESKTOP_COORDS)
            result["rect"] = (rect.x, rect.y, rect.width, rect.height)
        except ACCESS_ERRORS:
            result["rect"] = None
        try:
            result["description"] = normalize((node.description or "") + " " + relations(node, pyatspi.RELATION_DESCRIBED_BY))
        except ACCESS_ERRORS:
            result["description"] = ""
    return result


def accessibility(pid, *, ancestry=False):
    records = []
    visited = 0
    complete = True

    def walk(node, depth, parent=None):
        nonlocal visited, complete
        visited += 1
        require(visited <= 2200 and depth <= 55, "accessibility-unavailable")
        try:
            row = describe(node)
            if ancestry:
                row.update(id=visited - 1, parent=parent, depth=depth)
            records.append(row)
            for index in range(node.childCount):
                walk(node.getChildAtIndex(index), depth + 1, row.get("id"))
        except ACCESS_ERRORS:
            complete = False

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for index in range(desktop.childCount):
            child = desktop.getChildAtIndex(index)
            if belongs(child.get_process_id(), pid):
                walk(child, 0)
    except ACCESS_ERRORS:
        return []
    # Keep the ordinary rows available to the stock reader. Only a complete
    # walk can establish ancestry for the private diagnosis.
    if ancestry and not complete:
        for row in records:
            for field in ("id", "parent", "depth"):
                row.pop(field, None)
    return records


def matches(name, expected):
    return name == expected if isinstance(expected, str) else expected.fullmatch(name) is not None


def assignment_action(label, result):
    # A focus transfer appends the current result to the action's accessible
    # name. Without that transfer the same result is announced separately.
    return re.compile(re.escape(label) + "(?: " + re.escape(result) + ")?")


def controls(tree, name, roles):
    if roles == ENTRIES and name == QUESTION:
        return answers(tree, roles)
    found = [node for node in tree if matches(node["name"], name) and node["role"] in roles
             and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]]
    if roles == DISCLOSURES:
        # WebKit can expose a native summary as an unnamed role. Only these
        # exact summaries are eligible. Tab must still reach a unique, visible
        # control and opening it must reveal the corresponding saved evidence.
        if name in ("Entered manually, 1 linked", "Evidence used in this version"):
            found.extend(node for node in tree if node["role"] == "unknown"
                         and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]
                         and {"FOCUSABLE", "FOCUSED"} & node["states"]
                         and (node["name"] or node["text"].removeprefix("\ufffc")) == name)
        focusable = [node for node in found if {"FOCUSABLE", "FOCUSED"} & node["states"]]
        if focusable:
            return focusable
    return found


def unique_control(tree, name, roles, reason="control-unavailable"):
    found = controls(tree, name, roles)
    require(len(found) == 1, reason)
    return found[0]


def in_view(node, viewport):
    rect = node.get("rect")
    if not rect or rect[2] <= 0 or rect[3] <= 0 or not {"VISIBLE", "SHOWING"} <= node["states"]:
        return False
    left, top, width, height = viewport
    x, y, w, h = rect
    return left - 1 <= x and top - 1 <= y and x + w <= left + width + 1 and y + h <= top + height + 1


def text_values(node):
    return {value for value in (node["name"], node["text"]) if value}


def short_manual_result(rows, viewport, heading, status, action):
    reason = "listing-link"
    try:
        index = tree_index(rows)
    except (TypeError, ValueError):
        raise CheckFailure(reason) from None

    def ancestors(row):
        chain = []
        while row["parent"] is not None:
            chain.append(row["parent"])
            row = index[chain[-1]]
        return tuple(chain)

    def statement(scope, wording, roles):
        matching = {row["id"] for row in scope if row["role"] in roles and "VISIBLE" in row["states"]
                    and text_values(row) == {wording}}
        # A text leaf can repeat its containing paragraph's exact words.
        outer = [index[key] for key in matching if matching.isdisjoint(ancestors(index[key]))]
        require(len(outer) <= 1, reason)
        return outer[0] if outer else None

    choices = controls(rows, assignment_action(action, status), BUTTONS)
    require(len(choices) <= 1, reason)
    if not choices or choices[0]["name"] != f"{action} {status}":
        return False
    target = choices[0]
    path = ancestors(target)
    arrival = statement(rows, heading, {"heading"})
    if arrival is None or arrival["parent"] not in path:
        return False

    # The result heading precedes the decision area. Keep the listing evidence
    # and stand-alone result in the same branch as the continuation.
    parent = arrival["parent"]
    position = path.index(parent)
    branch = path[position - 1] if position else None
    scope = []
    for row in rows:
        chain = ancestors(row)
        local = branch in chain if branch is not None else row["parent"] == parent
        if local and not any(index[key]["role"] in BUTTONS for key in chain):
            scope.append(row)
    passive = {"paragraph", "label", "heading", "text", "static", "status bar", "alert", "section-text"}
    evidence = (arrival, statement(scope, TITLE, passive),
                statement(scope, f"{EMPLOYER} · Entered manually", passive),
                statement(scope, status, passive), target)
    if not all(row is not None and in_view(row, viewport) for row in evidence):
        return False

    # The native application and frame may report focus along the same path.
    # The existing ownership check still rejects focus in a different branch.
    focus_rows = [dict(row, states=row["states"] - {"FOCUSED"})
                  if row["id"] in path and row["role"] in ("application", "frame")
                  and "EDITABLE" not in row["states"] else row for row in rows]
    return owns_keyboard(focus_rows, target)


def opening_failure(tree):
    visible = {value for node in tree if "VISIBLE" in node["states"] for value in text_values(node)}
    for label, reason in (
        ("Your place was kept. Choose the action again to continue.", "packet-open-moved"),
        ("The listing or saved versions could not be verified. Load the packet again or go back.",
         "packet-open-unverified"),
        ("Loading application packet…", "packet-open-loading"),
        ("Loading the listing and saved versions…", "packet-open-loading"),
        ("Check this save", "packet-open-pending"),
        ("Read save status again", "packet-open-unreadable"),
        ("Load packet", "packet-open-reload"),
    ):
        if label in visible:
            return reason
    return "packet-open-editor"


def manual_history_row(rows, reference, label):
    reason = "reopen-packet-history-identity"
    if not rows:
        return None
    try:
        index = tree_index(rows)
    except ValueError:
        raise CheckFailure(reason) from None

    def named(scope, role, text):
        return [row for row in scope if row["role"] == role and text_values(row) == {text}
                and "VISIBLE" in row["states"]]

    def descendants(owner, scope):
        return [row for row in scope if owner["id"] in parents(row)]

    def parents(row):
        while row["parent"] is not None:
            row = index[row["parent"]]
            yield row["id"]

    headings = named(rows, "heading", "Application packet")
    if not headings:
        return None
    require(len(headings) == 1, reason)
    editor = index.get(headings[0]["parent"])
    require(editor is not None and editor["role"] in ("section", "panel", "landmark", "region")
            and "VISIBLE" in editor["states"], reason)
    scope = descendants(editor, rows)
    top = [row for row in scope if row["parent"] == editor["id"]]
    require(len(named(top, "heading", TITLE)) == len(named(top, "paragraph", GOAL)) ==
            len(named(top, "paragraph", "Entered manually · Listing ID " + reference)) == 1, reason)

    state = opening_failure(scope)
    if state in ("packet-open-pending", "packet-open-unreadable"):
        raise CheckFailure("reopen-packet-history-pending")
    if state in ("packet-open-unverified", "packet-open-moved"):
        raise CheckFailure("reopen-packet-history-unverified")
    if state == "packet-open-loading":
        return None

    histories = named(rows, "heading", "Saved versions")
    if not histories:
        ready = [row for row in scope if row["role"] in BUTTONS and "VISIBLE" in row["states"]
                 and text_values(row) == {"Review CV and cover letter"}]
        require(not ready, "reopen-packet-history-missing")
        return None
    require(len(histories) == 1, reason)
    history = index.get(histories[0]["parent"])
    require(history is not None and history["parent"] == editor["id"]
            and history["role"] in ("section", "panel", "landmark", "region")
            and "VISIBLE" in history["states"], reason)
    local = descendants(history, scope)
    versions = [row for row in scope if row["role"] in BUTTONS and "VISIBLE" in row["states"]
                and any(re.fullmatch(r"Open version [0-9]+ · .+", text) for text in text_values(row))]
    require(bool(versions), "reopen-packet-history-missing")
    require(len(versions) == 1, "reopen-packet-version")
    chosen = versions[0]
    require(chosen in local and tuple(index[key]["role"] for key in parents(chosen))[:2] ==
            ("list item", "list"), reason)
    require(chosen["name"] == label and text_values(chosen) == {label}, "reopen-packet-receipt-mismatch")
    return chosen if controls(local, label, BUTTONS) == [chosen] else None


def visible_text(tree, viewport):
    values = []
    for node in tree:
        if node["role"] in VISIBLE_TEXT_ROLES and in_view(node, viewport):
            values.append(node["name"])
            if node["text"] != node["name"]:
                values.append(node["text"])
    return normalize(" ".join(values))


MANUAL_LISTING_FIELDS = (
    ("title", TITLE), ("employer", EMPLOYER), ("address", ADDRESS), ("excerpt", EXCERPT),
    ("source-status", "Source unverified"), ("entry-method", "Entered manually"),
)


MANUAL_LISTING_TERMS = {
    "employer": "Employer", "address": "Original posting", "excerpt": "Excerpt",
    "source-status": "Source status", "entry-method": "Entry method",
}
MANUAL_TEXT_CHILDREN = {"paragraph", "text", "static", "label", "section-text"}


def manual_text_row(row, children, *, compare_parent=True):
    """Use the actual text child when the native container exposes one."""
    nested = children.get(row["id"], ())
    if not nested:
        return row
    if len(nested) == 1 and nested[0]["role"] in MANUAL_TEXT_CHILDREN and not children.get(nested[0]["id"]):
        child = nested[0]
        if (not {"EDITABLE", "FOCUSABLE", "FOCUSED"} & child["states"]
                and (not compare_parent or not text_values(row) or text_values(row) == text_values(child))):
            return child
    return None


def manual_pair(rows, label, children, *, missing_term=None):
    terms = [(i, text) for i, row in enumerate(rows) if row["role"] == "description term"
             and (text := manual_text_row(row, children)) is not None and text_values(text) == {label}]
    if len(terms) != 1:
        if not terms and missing_term is not None:
            missing_term()
        return None, len(terms) > 1
    i, text = terms[0]
    if "VISIBLE" not in (rows[i]["states"] & text["states"]):
        return None, False
    values = []
    for row in rows[i + 1:]:
        if row["role"] == "description term":
            break
        values.append(row)
    if len(values) != 1:
        return None, len(values) > 1
    return values[0], False


def manual_path_collapsed(row, index):
    while row is not None:
        if "COLLAPSED" in row["states"]:
            return True
        row = index.get(row["parent"])
    return False


def manual_reference_term_shape(listing, index, children, reference):
    """Describe only a refusal, using the already qualified description list."""
    label = "Listing ID"

    passive_roles = MANUAL_TEXT_CHILDREN | {
        "description term", "description value", "group", "section", "list", "list item",
    }

    def passive(row):
        return row["role"] in passive_roles and "EDITABLE" not in row["states"]

    def readable(row):
        return (passive(row) and "VISIBLE" in row["states"] and not manual_path_collapsed(row, index)
                and not {"FOCUSABLE", "FOCUSED"} & row["states"])

    def descendants(root):
        pending = list(reversed(children.get(root["id"], ())))
        while pending:
            row = pending.pop()
            if readable(row):
                yield row
                pending.extend(reversed(children.get(row["id"], ())))

    def compact(text):
        return "".join(text.replace("\ufffc", "").split())

    def decorated(text):
        return compact(text) == compact(label) or re.search(r"(?<!\w)Listing\s+ID(?!\w)", text)

    def text_leaf(row):
        return row["role"] in MANUAL_TEXT_CHILDREN and not children.get(row["id"]) and readable(row)

    def sole_text_child(row):
        nested = children.get(row["id"], ())
        return nested[0] if len(nested) == 1 and text_leaf(nested[0]) else None

    def caption(row):
        own = text_values(row)
        nested = children.get(row["id"], ())
        child = sole_text_child(row)
        child_text = text_values(child) if child is not None else set()
        if child_text == {label}:
            return "disagreement" if own and own != {label} else "child"
        if label in own:
            if len(own) > 1 or (child_text and child_text != {label}):
                return "disagreement"
            return "alternate" if row["parent"] == listing["id"] else "nested"
        if len(nested) > 1 and all(text_leaf(node) for node in nested):
            words = [text_values(node) for node in nested]
            if all(len(values) == 1 for values in words):
                joined = " ".join(next(iter(values)) for values in words)
                if compact(joined) == compact(label):
                    return "split"
        if any(decorated(text) for text in own | child_text):
            return "decorated"
        return None

    def containing_child(row, parent):
        while row["parent"] is not None:
            if row["parent"] == parent:
                return row
            row = index[row["parent"]]
        return None

    def unavailable_text(wanted):
        # A failed query and empty text are indistinguishable here. Only
        # categorize observed evidence within this one list on a refusal.
        eligible = {row["id"] for row in facts}
        blocked = False
        pending = [listing]
        while pending:
            parent = pending.pop()
            previous = None
            for row in children.get(parent["id"], ()):
                if not passive(row):
                    previous = None
                    continue
                pending.append(row)
                observed = text_values(row)
                if row["id"] not in eligible:
                    blocked |= observed == {wanted}
                    previous = None
                    continue
                if wanted == reference and observed == {reference}:
                    return "value-carrier"
                if not text_leaf(row) or len(observed) != 1:
                    previous = None
                    continue
                part = next(iter(observed))
                if previous and part and (previous + " " + part if wanted == label else previous + part) == wanted:
                    return "caption-fragments" if wanted == label else "value-fragments"
                previous = part
        if blocked:
            return "caption-state" if wanted == label else "value-state"
        if wanted == reference:
            return "value-unobserved"
        if not children.get(listing["id"]):
            return "list-empty"
        if any(text_values(row) == {reference} for row in facts):
            if any(row["role"] == "description term" and not text_values(row)
                   and not children.get(row["id"]) for row in facts):
                return "caption-empty-with-value"
            return "caption-unobserved-with-value"
        return "caption-unobserved"

    facts = list(descendants(listing))
    captions = [(row, kind) for row in facts if (kind := caption(row)) is not None]
    # Only a single immediate text child can corroborate its caption parent.
    echoed_captions = {child["id"] for row, _ in captions if (child := sole_text_child(row)) is not None}
    captions = [(row, kind) for row, kind in captions if row["id"] not in echoed_captions]
    if not captions:
        return unavailable_text(label)
    if len(captions) != 1:
        return "disputed"
    term, kind = captions[0]
    values = [(row, text_values(row)) for row in facts
              if row["role"] == "description value" or row["role"] in MANUAL_TEXT_CHILDREN
              if any(re.fullmatch(LISTING_ID, text) for text in text_values(row))]
    # Collapse one immediate value echo without hiding competing children.
    echoed_values = {child["id"] for row, texts in values
                     if (child := sole_text_child(row)) is not None and text_values(child) == texts}
    values = [(row, texts) for row, texts in values if row["id"] not in echoed_values]
    siblings = children[term["parent"]]
    position = siblings.index(term) + 1
    adjacent = siblings[position] if position < len(siblings) else None

    def in_slot(row):
        return adjacent is not None and (row is adjacent or containing_child(row, adjacent["id"]) is not None)

    matching = [row for row, texts in values if reference in texts]
    if (len(matching) > 1 or any(reference in texts and texts != {reference} for _, texts in values)
            or sum(in_slot(row) for row, _ in values) > 1
            or any(in_slot(row) and texts != {reference} for row, texts in values)):
        return "disputed"
    if not matching:
        return unavailable_text(reference)
    value = matching[0]
    if in_slot(value):
        location = "adjacent" if term["parent"] == listing["id"] else "grouped"
    elif containing_child(value, listing["id"]) is containing_child(term, listing["id"]):
        return "disputed"
    else:
        location = "outside"
    return f"{kind}-{location}"


def manual_article_sample(rows, reference, *, diagnose=None, diagnose_term=None):
    """Return a bound article, None for unavailable evidence or False for a disagreement."""
    index = tree_index(rows)
    children = {}
    for row in rows:
        children.setdefault(row["parent"], []).append(row)

    base = f"Assess for this goal for {TITLE}, entered manually, listing "
    label = base + reference
    named_actions = [row for row in rows if row["role"] in BUTTONS and row["name"] == label]
    exact = bool(named_actions)

    def rejected(detail, result=None):
        if diagnose is not None and (exact or result is False or detail == "action-absent"):
            diagnose(detail, result is False)
        return result

    if len(named_actions) > 1:
        return rejected("action-ambiguous", False)
    if not named_actions:
        # A foreign card alone proves nothing. An alternate action on the
        # article whose own ID still matches is a positive disagreement.
        named_actions = [row for row in rows if row["role"] in BUTTONS and row["name"].startswith(base)
                         and re.fullmatch(LISTING_ID, row["name"][len(base):])]
    if len(named_actions) != 1:
        if not named_actions and any(row["role"] == "article" and "VISIBLE" in row["states"] for row in rows):
            return rejected("action-absent")
        return None
    if "VISIBLE" not in named_actions[0]["states"]:
        return rejected("node-state")
    action = named_actions[0]
    parent = index.get(action["parent"])
    if parent is None:
        return rejected("owner-missing")
    if "VISIBLE" not in parent["states"] or manual_path_collapsed(action, index):
        return rejected("node-state")
    if (parent["role"] == "article" or any(row["role"] in ("heading", "description list")
                                          for row in children.get(parent["id"], ()))):
        return rejected("owner-flattened", False if exact else None)

    articles = []
    alternate = []
    # WebKit may flatten the action wrapper into the row. Otherwise only
    # the wrapper's direct siblings can be the article that owns the action.
    for owner in (parent, index.get(parent["parent"])):
        if owner is None or "VISIBLE" not in owner["states"]:
            continue
        for article in children.get(owner["id"], ()):
            if article["id"] == parent["id"] or "VISIBLE" not in article["states"]:
                continue
            body = children.get(article["id"], ())
            if article["role"] not in ("article", "section", "panel"):
                if exact and article["role"] in ("group", "list item"):
                    roles = [row["role"] for row in body if "VISIBLE" in row["states"]]
                    if roles.count("heading") == 1 and roles.count("description list") == 1:
                        alternate.append(article)
                continue
            headings = [row for row in body if row["role"] == "heading"]
            lists = [row for row in body if row["role"] == "description list"]
            if headings or lists:
                articles.append((headings, lists, body))
    if len(articles) > 1:
        return rejected("article-ambiguous", False if exact else None)
    if not articles:
        if len(alternate) > 1:
            return rejected("article-ambiguous")
        return rejected("article-alternate" if alternate else "article-missing")
    headings, lists, body = articles[0]
    if len(headings) > 1 or len(lists) > 1:
        return rejected("article-structure", False if exact else None)
    if not headings:
        return rejected("heading-missing")
    if not lists:
        heading = headings[0]
        displayed = manual_text_row(heading, children)
        if (not exact or displayed is None or text_values(displayed) != {TITLE}
                or "VISIBLE" not in (heading["states"] & displayed["states"])
                or manual_path_collapsed(heading, index)):
            return rejected("description-missing")

        candidates = [body]
        candidates.extend(children.get(row["id"], ()) for row in body
                          if row["role"] in ("group", "list", "section") and "VISIBLE" in row["states"]
                          and not manual_path_collapsed(row, index))
        matches = 0
        for candidate in candidates:
            identifier, duplicate = manual_pair(candidate, "Listing ID", children)
            if duplicate:
                return rejected("article-structure")
            if identifier is None or identifier["role"] != "description value":
                continue
            displayed_id = manual_text_row(identifier, children)
            if (displayed_id is not None and text_values(displayed_id) == {reference}
                    and "VISIBLE" in (identifier["states"] & displayed_id["states"])
                    and not manual_path_collapsed(displayed_id, index)):
                matches += 1
        if matches > 1:
            return rejected("article-structure")
        return rejected("description-alternate" if matches == 1 else "description-missing")
    if ("VISIBLE" not in lists[0]["states"] or manual_path_collapsed(lists[0], index)
            or "COLLAPSED" in headings[0]["states"]):
        return rejected("article-state")

    heading = headings[0]
    displayed_heading = manual_text_row(heading, children)
    if displayed_heading is None or not text_values(displayed_heading):
        return rejected("displayed-text")
    listing_facts = children.get(lists[0]["id"], ())
    term_missing = False

    def missing_term():
        nonlocal term_missing
        term_missing = True

    identifier, duplicate = manual_pair(listing_facts, "Listing ID", children, missing_term=missing_term)
    if duplicate:
        return rejected("reference-pair", False if exact else None)
    if identifier is None or identifier["role"] != "description value":
        if term_missing and exact and diagnose_term is not None:
            if (text_values(displayed_heading) != {TITLE}
                    or "VISIBLE" not in (heading["states"] & displayed_heading["states"])
                    or manual_path_collapsed(displayed_heading, index)):
                diagnose_term("heading-unverified")
            else:
                diagnose_term(manual_reference_term_shape(lists[0], index, children, reference))
        return rejected("reference-term" if term_missing else "reference-pair")
    displayed_id = manual_text_row(identifier, children)
    if displayed_id is None or not text_values(displayed_id):
        return rejected("displayed-text")
    if not exact:
        return rejected("identity", False) if text_values(displayed_id) == {reference} else None
    if text_values(displayed_heading) != {TITLE} or text_values(displayed_id) != {reference}:
        return rejected("identity", False)
    if "VISIBLE" not in (heading["states"] & displayed_heading["states"]
                         & identifier["states"] & displayed_id["states"]):
        return rejected("article-state")
    for row in rows:
        if row["id"] != identifier["id"] and row["role"] == "description value":
            displayed = manual_text_row(row, children)
            if displayed is not None and text_values(displayed) == {reference}:
                return rejected("identity", False)
    return heading, displayed_heading, action, listing_facts, children


def diagnostic_bounds(row):
    rect = row.get("rect")
    if (isinstance(rect, (tuple, list)) and len(rect) == 4 and all(type(value) is int for value in rect)
            and rect[2] > 0 and rect[3] > 0):
        return tuple(rect)
    return None


def manual_field_geometry(row, viewport):
    if not {"VISIBLE", "SHOWING"} <= row["states"]:
        return None
    rect = diagnostic_bounds(row)
    readable = row["role"] in VISIBLE_TEXT_ROLES
    if not rect:
        return "bounds-unavailable" if readable else None
    if in_view(row, viewport):
        return None if readable else "role"
    if not readable:
        return None
    x, y, width, height = rect
    left, top, client_width, client_height = viewport
    intersects = (x < left + client_width and x + width > left and
                  y < top + client_height and y + height > top)
    return "clipped" if intersects else "outside"


class ManualListingEvidence:
    def __init__(self, reference):
        self.reference = reference
        self.seen = set()
        self.causes = {field: set() for field, _ in MANUAL_LISTING_FIELDS}
        self.conflicts = set()
        self.bound = False
        self.unbound = False
        self.identity_conflict = False
        self.binding_conflict = None
        self.binding_boundary = None
        self.reference_term_shape = None
        self.incomplete = False
        self.previous = None
        self.stationary = False
        self.anchors = None

    def binding_diagnostic(self, detail, conflict):
        if conflict and self.binding_conflict is None:
            self.binding_conflict = detail
        if (self.binding_boundary is None or
                MANUAL_LISTING_BINDING_DETAILS.index(detail) >
                MANUAL_LISTING_BINDING_DETAILS.index(self.binding_boundary)):
            self.binding_boundary = detail

    def record_reference_term_shape(self, shape):
        if self.reference_term_shape is None:
            self.reference_term_shape = shape
        elif self.reference_term_shape != shape:
            self.reference_term_shape = "conflict"

    def collect(self, rows, viewport):
        self.anchors = None
        try:
            article = manual_article_sample(rows, self.reference, diagnose=self.binding_diagnostic,
                                            diagnose_term=self.record_reference_term_shape)
        except (TypeError, ValueError):
            self.incomplete = True
            if rows:
                self.binding_diagnostic("ancestry", False)
            return
        if article is False:
            self.identity_conflict = True
            self.seen.clear()
        if article is None or self.identity_conflict:
            self.unbound = True
            return
        self.bound = True
        heading, title, action, facts, children = article
        self.anchors = heading, action
        for field, expected in MANUAL_LISTING_FIELDS:
            if field == "title":
                row, displayed, expected_role = heading, title, "heading"
            else:
                row, duplicate = manual_pair(facts, MANUAL_LISTING_TERMS[field], children)
                if duplicate:
                    self.conflicts.add(field)
                    self.seen.discard(expected)
                if row is None:
                    continue
                displayed = manual_text_row(row, children, compare_parent=False)
                expected_role = "description value"
            if displayed is None or "VISIBLE" not in row["states"]:
                continue
            current = (row["role"] == expected_role and diagnostic_bounds(displayed)
                       and in_view(displayed, viewport))
            shown = text_values(displayed)
            container_text = text_values(row)
            if shown != {expected} or (container_text and container_text != shown):
                if current and shown:
                    self.conflicts.add(field)
                    self.seen.discard(expected)
                continue
            if field in self.conflicts:
                continue
            if current:
                self.seen.add(expected)
            elif cause := manual_field_geometry(displayed, viewport):
                self.causes[field].add(cause)

    def sample(self, rows, viewport, downward):
        previous, self.previous = self.previous, None
        if not rows:
            self.incomplete = True
            return
        if self.anchors is None:
            return
        heading, action = self.anchors
        # A retained rectangle cannot vouch for a step once either anchor stops showing.
        if not {"VISIBLE", "SHOWING"} <= (heading["states"] & action["states"]):
            return
        heading_bounds = diagnostic_bounds(heading)
        action_bounds = diagnostic_bounds(action)
        if heading_bounds is None or action_bounds is None:
            return
        left, top, width, height = viewport
        x, y, action_width, _ = action_bounds
        below = y >= top + height and left <= x and x + action_width <= left + width
        self.previous = viewport, heading_bounds, action_bounds, action["role"], below
        if downward and below and previous == self.previous:
            self.stationary = True

    def public_reason(self, diagnostic):
        if not self.bound or self.identity_conflict:
            detail = self.binding_conflict if self.identity_conflict else self.binding_boundary
            if detail == "reference-term" and self.reference_term_shape is not None:
                detail += "-" + self.reference_term_shape
            return "listing-evidence-binding" if detail is None else f"listing-evidence-binding-{detail}"
        for field, expected in MANUAL_LISTING_FIELDS:
            if expected not in self.seen:
                suffix = "-" + diagnostic[1] if diagnostic and diagnostic[0] == field else ""
                return f"listing-evidence-{field}{suffix}"
        return "listing-evidence"

    def reason(self):
        if not self.bound or self.unbound:
            return None
        for field, expected in MANUAL_LISTING_FIELDS:
            if expected in self.seen:
                continue
            reasons = self.causes[field]
            if field in self.conflicts:
                return None
            if len(reasons) == 1:
                return field, next(iter(reasons))
            if reasons == {"clipped", "outside"}:
                return field, "clipped"
            if reasons:
                return None
            if self.stationary:
                return field, "motion-unobserved"
            if self.incomplete:
                return field, "sampling"
            return None
        return None


def document_marks(tree, viewport):
    marks = set()
    section = None
    for node in tree:
        values = text_values(node)
        if node["role"] == "heading" and "VISIBLE" in node["states"]:
            if "CV" in values:
                section = "cv"
            elif "Cover letter" in values:
                section = "letter"
            elif "Saved versions" in values:
                section = None
        if not section or node["role"] not in VISIBLE_TEXT_ROLES or not in_view(node, viewport):
            continue
        if CONTRIBUTION in values:
            marks.add(section + "-contribution")
        if section == "letter" and MOTIVATION in values:
            marks.add("letter-motivation")
    return marks


def timestamp_matches(tree, viewport, kind):
    pattern = (rf"Saved on this device ({STAMP})" if kind == "assessment"
               else rf"Saved ({STAMP}) · evidence reviewed {STAMP}")
    found = set()
    for node in tree:
        if node["role"] in VISIBLE_TEXT_ROLES and in_view(node, viewport):
            for value in text_values(node):
                found.update(re.findall(pattern, value))
    return found


def prohibited_controls(tree):
    forbidden = ("Review application", "Use this version in agent session",
                 "Send approved application", "Approve application", "Send application",
                 "Use " + TITLE)
    return {node["name"] for node in tree if node["role"] in BUTTONS
            and "VISIBLE" in node["states"]
            and any(node["name"] == name or node["name"].startswith(name + ",") for name in forbidden)}

def group_gone(pid):
    try:
        os.killpg(pid, 0)
        return False
    except ProcessLookupError:
        return True


def force_group(process):
    for sig in (signal.SIGTERM, signal.SIGKILL):
        if group_gone(process.pid):
            break
        try:
            os.killpg(process.pid, sig)
        except ProcessLookupError:
            break
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
    return group_gone(process.pid)


class Desktop:
    def __init__(self, launcher, digest):
        self.launcher = launcher
        self.image = launcher.resolve(strict=True)
        self.digest = digest
        self.manager = None
        self.past_processes = set()

    def __enter__(self):
        try:
            require(re.fullmatch(r":[0-9]+", os.environ.get("DISPLAY", "")) and
                    Path(os.environ["XAUTHORITY"]).is_file() and bool(os.environ["DBUS_SESSION_BUS_ADDRESS"]), "session-start")
            input_command("dbus-update-activation-environment", "DISPLAY", "XAUTHORITY", reason="session-start")
            keys = input_command("gsettings", "list-keys", "org.gnome.desktop.interface", reason="session-start")
            if "toolkit-accessibility" in keys.splitlines():
                input_command("gsettings", "set", "org.gnome.desktop.interface", "toolkit-accessibility", "true", reason="session-start")
            input_command("gdbus", "call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
                          "--method", "org.a11y.Bus.GetAddress", reason="accessibility-unavailable")
            self.manager = subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            for _ in range(60):
                require(self.manager.poll() is None, "session-start")
                if subprocess.run(["wmctrl", "-m"], capture_output=True, timeout=3).returncode == 0:
                    return self
                time.sleep(0.1)
            raise CheckFailure("session-start")
        except Exception:
            if self.manager:
                force_group(self.manager)
            raise

    def __exit__(self, exc_type, exc_value, traceback):
        if self.manager and not force_group(self.manager) and exc_type is None:
            raise CheckFailure("scope-retirement")

    @contextmanager
    def launch(self):
        require(self.launcher.resolve(strict=True) == self.image and sha(self.image.read_bytes()) == self.digest, "window-identity")
        process = subprocess.Popen([self.launcher], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        app = None
        try:
            generation = process_start(process.pid)
            require((process.pid, generation) not in self.past_processes, "window-identity")
            self.past_processes.add((process.pid, generation))
            app = Window(process, generation, self.image, self.digest)
            app.ready()
            yield app
            require(app.closed, "window-close")
        finally:
            if not app or not app.closed:
                force_group(process)


class Window:
    def __init__(self, process, generation, image, digest):
        self.process, self.generation, self.image, self.digest = process, generation, image, digest
        self.window = None
        self.viewport = None
        self.descendants = set()
        self.closed = False
        self.observations = []
        self.saved_assessment_time = None
        self.saved_packet_time = None
        self.listing_ref = None

    def identity(self):
        pid = self.process.pid
        proc = Path("/proc") / str(pid)
        require(self.process.poll() is None and proc.stat().st_uid == os.geteuid()
                and process_start(pid) == self.generation and (proc / "exe").resolve(strict=True) == self.image, "window-identity")

    def ready(self):
        deadline = time.monotonic() + 35
        while time.monotonic() < deadline:
            require(self.process.poll() is None, "window-start")
            listing = subprocess.run(["wmctrl", "-lp"], capture_output=True, timeout=3)
            if listing.returncode == 0:
                rows = [line.split(None, 4) for line in listing.stdout.decode(errors="replace").splitlines()]
                matches = [row for row in rows if len(row) == 5 and row[2] == str(self.process.pid) and row[4] == "Kareero"]
                if matches:
                    require(len(matches) == 1, "window-identity")
                    self.window = matches[0][0]
                    self.identity()
                    input_command("wmctrl", "-ia", self.window, reason="window-identity")
                    for _ in range(30):
                        current = input_command("xdotool", "getactivewindow", reason="window-identity").strip()
                        if current.isdigit() and int(current) == int(self.window, 16):
                            break
                        time.sleep(0.1)
                    else:
                        raise CheckFailure("window-identity")
                    self.wait(lambda tree: bool(controls(tree, "Today", BUTTONS)), "accessibility-unavailable", seconds=25)
                    self.descendants.update(owned_descendants(self.process.pid))
                    rect = self.client()
                    require(rect[2] >= 600 and rect[3] >= 480, "window-identity")
                    self.viewport = {"width": rect[2], "height": rect[3]}
                    return
            time.sleep(0.15)
        raise CheckFailure("window-start")

    def active(self):
        self.identity()
        actual = input_command("xdotool", "getactivewindow", reason="window-identity").strip()
        require(actual.isdigit() and int(actual) == int(self.window, 16), "window-identity")

    def client(self):
        info = input_command("xwininfo", "-id", self.window, reason="window-identity")
        fields = [re.search(pattern, info) for pattern in (r"Absolute upper-left X:\s+(-?\d+)",
                  r"Absolute upper-left Y:\s+(-?\d+)", r"Width:\s+(\d+)", r"Height:\s+(\d+)")]
        require(all(fields), "window-identity")
        return tuple(int(match.group(1)) for match in fields)

    def snapshot(self):
        self.active()
        self.descendants.update(owned_descendants(self.process.pid))
        if getattr(self, "_form_observation", False):
            return fresh_snapshot(self, require, "packet-form-reader")
        tree = (accessibility(self.process.pid, ancestry=True) if getattr(self, "_manual_listing_observation", False)
                else accessibility(self.process.pid))
        self.active()
        return tree

    def wait(self, predicate, reason="control-unavailable", seconds=15):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            tree = self.snapshot()
            if tree and predicate(tree):
                return tree
            time.sleep(0.10)
        raise CheckFailure(reason)

    def expect(self, name, roles=BUTTONS, reason="control-unavailable"):
        tree = self.wait(lambda rows: bool(controls(rows, name, roles)), reason)
        return unique_control(tree, name, roles, reason)

    def key(self, key, reason="control-unavailable"):
        self.active()
        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)

    def visible(self, node, reason="control-unavailable"):
        require(in_view(node, self.client()), reason)

    def focus(self, name, roles=BUTTONS, reason="control-unavailable", *, witness=None,
              geometry_reason=None, input_reason=None):
        form = field_reason(reason)
        if form:
            if name == QUESTION and roles == ENTRIES:
                return reach_answer(self, roles, form, require)
            return reach_field(self, name, roles, form, require)
        if witness is None:
            self.expect(name, roles, reason)
        deadline = time.monotonic() + 28
        for _ in range(90):
            require(time.monotonic() < deadline, reason)
            rows = self.snapshot()
            if witness is None:
                selected = controls(rows, name, roles)
            else:
                current = witness(rows)
                require(current is not None and focused_control(rows)[1], reason)
                selected = [current]
            require(len(selected) <= 1, reason)
            if selected and "FOCUSED" in selected[0]["states"]:
                self.visible(selected[0], geometry_reason or reason)
                return selected[0]
            self.key("Tab", input_reason or reason)
            time.sleep(0.06)
        raise CheckFailure(reason)

    def focused_in_view(self, name, roles, reason, checked=False, value=None):
        form = any(reason.startswith(prefix) for prefix in ("first-fact-field-", "packet-fact-", "capture-fact-", "packet-motivation-",
                    "capture-packet-motivation-", "capture-packet-approval-", "packet-cv-wording-",
                    "packet-letter-wording-", "capture-packet-wording-"))
        def choices(rows):
            return field_choices(rows, name, roles) if form else controls(rows, name, roles)

        def ready(rows):
            selected = choices(rows)
            if len(selected) != 1:
                return False
            node = selected[0]
            return ("FOCUSED" in node["states"] and (not checked or "CHECKED" in node["states"])
                    and (value is None or node["text"] == normalize(value))
                    and (not form or (len(field_candidates(rows, name)) == 1
                         and owns_keyboard(rows, node)))
                    and in_view(node, self.client()))

        rows = self.wait(ready, reason, seconds=4 if form else 2)
        require(ready(rows), reason)
        return choices(rows)[0]

    def click(self, name, reason="control-unavailable", roles=BUTTONS):
        self.focus(name, roles, reason)
        self.key("Return", reason)

    def return_focus(self, name):
        tree = self.wait(lambda rows: any("FOCUSED" in node["states"]
                                         for node in controls(rows, name, BUTTONS)), "return-focus")
        node = unique_control(tree, name, BUTTONS, "return-focus")
        require("FOCUSED" in node["states"], "return-focus")
        self.visible(node, "return-focus")

    def type(self, name, value, reason="control-unavailable"):
        self.focus(name, ENTRIES, reason)
        form = field_reason(reason)
        entry = form + "-entry" if form else reason
        self.key("ctrl+a", entry)
        if form:
            self.focused_in_view(name, ENTRIES, entry)
        self.active()
        input_command("xdotool", "type", "--clearmodifiers", "--delay", "8", value, reason=entry)
        if form:
            self.focused_in_view(name, ENTRIES, form + "-readback", value=value)
        else:
            self.wait(lambda rows: any("FOCUSED" in node["states"] and node["text"] == normalize(value)
                                       for node in controls(rows, name, ENTRIES)), reason)

    def toggle(self, name, reason):
        node = self.focus(name, CHECKBOXES, reason)
        form = field_reason(reason)
        if form:
            require("CHECKED" not in node["states"], form + "-already-selected")
            self.key("space", form + "-key")
            self.focused_in_view(name, CHECKBOXES, form + "-readback", checked=True)
            return
        if "CHECKED" not in node["states"]:
            self.key("space", reason)
        self.wait(lambda rows: any("CHECKED" in node["states"] for node in controls(rows, name, CHECKBOXES)), reason)

    def disclose(self, name, reason, *, geometry_reason=None, input_reason=None, activation_reason=None):
        if geometry_reason is None and input_reason is None:
            node = self.focus(name, DISCLOSURES, reason)
        else:
            node = self.focus(name, DISCLOSURES, reason,
                              geometry_reason=geometry_reason, input_reason=input_reason)
        if "EXPANDED" not in node["states"]:
            self.key("Return", activation_reason or reason)

    def select_first(self, name, expected, reason):
        node = self.focus(name, SELECTS, reason)
        if expected not in node["selected"]:
            self.key("Home", reason)
        # WebKit's native select may not report the active option through AT-SPI.
        # The subsequent findings verify both selected values and the match.
        current = self.focus(name, SELECTS, reason)
        if current["selected"]:
            require(expected in current["selected"], reason)

    def select_quote(self):
        reason = "assessment-review"
        name = "Placement evidence"
        quote = "Exact excerpt from this posting (up to 400 characters)"
        self.focus(name, SELECTS, reason)
        # This native select has two options for an entered listing. The
        # interpretation is the final option, with its own formerly hidden fields.
        self.key("End", reason)
        for _ in range(10):
            if controls(self.snapshot(), quote, ENTRIES):
                return
            time.sleep(0.10)
        self.focus(name, SELECTS, reason)
        self.key("Down", reason)
        self.expect(quote, ENTRIES, reason)

    def wheel(self, direction, count, reason):
        self.active()
        left, top, _, height = self.client()
        # The document's left padding lies outside inputs and native select controls.
        input_command("xdotool", "mousemove", str(left + 8), str(top + height // 2),
                      "click", "--repeat", str(count), str(direction), reason=reason)

    def scan(self, collect, done, reason, incomplete_reason=None, *, sample=None):
        deadline = time.monotonic() + 24
        # Sweep from the current view, then the document top, then down. Each
        # observation uses the active installed window and its current client bounds.
        for phase in range(3):
            passes = (1, 1, 22)[phase]
            if phase == 1:
                self.wheel(4, 36, reason)
                time.sleep(0.17)
            for step in range(passes):
                if not time.monotonic() < deadline:
                    raise CheckFailure(incomplete_reason() if incomplete_reason else reason)
                tree = self.snapshot()
                viewport = None
                if tree:
                    viewport = self.client()
                    collect(tree, viewport)
                    if done():
                        return
                if sample is not None:
                    sample(tree, viewport, phase == 2 and step > 0)
                if phase == 2:
                    self.wheel(5, 2, reason)
                    time.sleep(0.13)
        raise CheckFailure(incomplete_reason() if incomplete_reason else reason)

    def observe(self, *values, reason, missing_reasons=()):
        seen = set()

        def collect(tree, viewport):
            text = visible_text(tree, viewport)
            seen.update(value for value in values if value in text)

        def incomplete_reason():
            return next((failure for value, failure in missing_reasons if value not in seen), reason)

        def done():
            return len(seen) == len(set(values))

        self.scan(collect, done, reason, incomplete_reason if missing_reasons else None)

    def read_timestamp(self, kind, reason):
        found = set()

        def collect(tree, viewport):
            found.update(timestamp_matches(tree, viewport, kind))
            require(len(found) <= 1, reason)

        self.scan(collect, lambda: len(found) == 1, reason)
        return next(iter(found))

    def observe_documents(self):
        seen = set()

        def collect(tree, viewport):
            seen.update(document_marks(tree, viewport))

        def incomplete_reason():
            if not seen:
                return "packet-documents-unseen"
            if "cv-contribution" not in seen:
                return "packet-cv-contribution"
            if not {"letter-motivation", "letter-contribution"} & seen:
                return "packet-letter-document"
            if "letter-motivation" not in seen:
                return "packet-letter-motivation"
            if "letter-contribution" not in seen:
                return "packet-letter-contribution"
            return "packet-document-scan"

        # The same sweep still requires every document marker. Only an exhausted
        # sweep reports which marker was missing; input and window errors keep
        # their own failure reason.
        self.scan(collect, lambda: DOCUMENT_MARKS <= seen, "packet-document-scan", incomplete_reason)

    def no_delivery(self):
        tree = self.wait(bool, "prohibited-control")
        require(not prohibited_controls(tree), "prohibited-control")

    def mark(self, stage):
        require(stage not in self.observations, "native-state")
        self.observations.append(stage)

    def manual_action(self, action, reason, *, exposure_reason=None):
        base = f"{action} for {TITLE}, entered manually, listing "
        expected = re.compile(re.escape(base) + LISTING_ID)
        if exposure_reason is None:
            node = self.expect(expected, reason=reason)
        else:
            # Use the same polling window as expect. The companion action can
            # establish row exposure while the exact assessment action is absent.
            companion = re.compile(re.escape(f"Prepare application packet for {TITLE}, entered manually, listing ")
                                   + LISTING_ID)
            exposed = False

            def assessment_available(rows):
                nonlocal exposed
                if controls(rows, expected, BUTTONS):
                    return True
                exposed = exposed or bool(controls(rows, companion, BUTTONS))
                return False

            try:
                rows = self.wait(assessment_available, exposure_reason)
            except CheckFailure as failed:
                if failed.reason != exposure_reason or not exposed:
                    raise
                raise CheckFailure(reason) from None
            node = unique_control(rows, expected, BUTTONS, reason)
        reference = node["name"][len(base):]
        if self.listing_ref is None:
            self.listing_ref = reference
        require(reference == self.listing_ref, reason)
        return node["name"]

    def listing_details(self, reason, *, missing_reason=None):
        values = tuple(value for _, value in MANUAL_LISTING_FIELDS)
        if missing_reason is None:
            self.observe(*values, reason=reason)
            return
        missing = tuple((value, missing_reason) for value in values)
        reference = getattr(self, "listing_ref", None)
        if missing_reason != "listing-evidence":
            self.observe(*values, reason=reason, missing_reasons=missing)
            return
        require(isinstance(reference, str) and re.fullmatch(LISTING_ID, reference), missing_reason)
        previous = getattr(self, "_manual_listing_observation", False)
        self._manual_listing_observation = True
        try:
            evidence = ManualListingEvidence(reference)
            try:
                self.scan(evidence.collect, lambda: len(evidence.seen) == len(values), reason,
                          lambda: missing_reason, sample=evidence.sample)
            except CheckFailure as failed:
                if failed.reason == missing_reason:
                    diagnostic = evidence.reason()
                    if diagnostic is not None:
                        failed.manual_listing_diagnostic = diagnostic
                    failed.manual_listing_public_reason = evidence.public_reason(diagnostic)
                raise
        finally:
            self._manual_listing_observation = previous

    def read_assessment(self, heading, reason):
        self.observe(heading, "Placement type · Match", "Your interpretation matches the requested placement type.",
                     EXCERPT, GOAL, TITLE, ADDRESS, reason=reason)
        matched = set()

        def collect(tree, viewport):
            if re.search(r"Your criterion.{0,80}\binternship\b.{0,80}Observed.{0,80}\binternship\b",
                         visible_text(tree, viewport)):
                matched.add("placement")

        self.scan(collect, lambda: bool(matched), reason)

    def read_packet(self, review=False, *, first_fact=False):
        heading = "Review both documents" if review else "Version 1"
        self.observe(heading, TITLE, GOAL, ADDRESS, EXCERPT, "Source unverified",
                     reason="packet-overview-scan",
                     missing_reasons=((heading, "packet-overview-heading"),
                                      (TITLE, "packet-overview-listing"),
                                      (GOAL, "packet-overview-listing"),
                                      (ADDRESS, "packet-overview-address"),
                                      (EXCERPT, "packet-overview-excerpt"),
                                      ("Source unverified", "packet-overview-provenance")))
        if first_fact:
            observe_document_pair(self, TITLE, CONTRIBUTION, MOTIVATION, require)
        else:
            self.observe_documents()
        self.disclose("Evidence used in this version", "packet-evidence-disclosure")
        self.observe(CONTRIBUTION, SOURCE, reason="packet-evidence-scan",
                     missing_reasons=((CONTRIBUTION, "packet-evidence-contribution"),
                                      (SOURCE, "packet-evidence-source")))

    def continue_short_manual_result(self, heading, status, action):
        reason = "listing-link"
        with form_observation(self):
            self.wait(lambda rows: short_manual_result(rows, self.client(), heading, status, action), reason)
            self.key("Return", reason)

    def prepare(self, *, first_fact=False):
        if not first_fact:
            self.click("Career profile", "fact-review")
            self.click("Add a fact", "fact-review")
            self.type("What did you do?", CONTRIBUTION, "fact-review")
            self.type("Source reference", SOURCE, "fact-review")
            self.click("Review fact", "fact-review")
            self.expect("Confirm and save", reason="fact-review")
            self.observe("Review fact", CONTRIBUTION, SOURCE, "Not yet confirmed", reason="fact-review")
            self.click("Confirm and save", "fact-review")
            self.expect("Add a fact", reason="fact-review")
            self.observe("Confirmed by you", CONTRIBUTION, SOURCE, reason="fact-review")
            self.mark("fact-confirmed")

            self.click("Back to Today", "goal-save")
        self.click("Create a goal", "goal-save")
        self.type("Goal title", GOAL, "goal-save")
        self.click("Save goal", "goal-save")
        self.expect("Open goal", reason="goal-save")
        self.observe(GOAL, "Goal saved on this device", reason="goal-save")
        self.click("Open goal", "goal-save")
        self.expect("Add listing manually", reason="goal-save")
        self.observe(GOAL, "Saved on this device", reason="goal-save")
        self.mark("goal-saved")

        self.click("Add listing manually", "listing-review")
        for label, value in (("Listing title", TITLE), ("Original posting URL", ADDRESS),
                             ("Employer (optional)", EMPLOYER), ("Excerpt (optional)", EXCERPT)):
            self.type(label, value, "listing-review")
        self.click("Review listing", "listing-review")
        self.expect("Save listing", reason="listing-review")
        self.observe("Review listing", TITLE, ADDRESS, EMPLOYER, EXCERPT, reason="listing-review")
        self.mark("listing-reviewed")
        self.click("Save listing", "listing-link")
        unassigned = "This listing is saved without a goal."
        self.continue_short_manual_result("Listing saved", unassigned, "Choose a saved goal")
        self.expect("Saved goal", SELECTS, "listing-link")
        self.observe("Destination · " + GOAL, reason="listing-link")
        self.click("Link to selected goal", "listing-link")
        linked = "Linked to " + GOAL + " on this device."
        self.continue_short_manual_result("Listing linked", linked, "Return to this goal")
        self.expect("Entered manually, 1 linked", DISCLOSURES, "listing-link")
        self.mark("listing-linked")

        self.disclose("Entered manually, 1 linked", "listing-shelf-focus", geometry_reason="listing-shelf-geometry",
                      input_reason="listing-link", activation_reason="listing-shelf-activation")
        assess = self.manual_action("Assess for this goal", "listing-assessment-control",
                                    exposure_reason="listing-row-exposure")
        self.listing_details("listing-link", missing_reason="listing-evidence")
        self.mark("manual-listing-opened")

        self.click(assess, "assessment-review")
        self.expect("Review findings", reason="assessment-review")
        self.listing_details("assessment-review")
        self.toggle("Placement type", "assessment-review")
        self.select_first("Desired placement", "Internship", "assessment-review")
        self.select_quote()
        self.type("Exact excerpt from this posting (up to 400 characters)", EXCERPT, "assessment-review")
        self.select_first("Placement stated by the excerpt", "Internship", "assessment-review")
        self.click("Review findings", "assessment-review")
        self.expect("Save assessment", reason="assessment-review")
        self.read_assessment("Review findings", "assessment-review")
        self.mark("assessment-reviewed")
        self.click("Save assessment", "assessment-save")
        self.expect("Assess again", reason="assessment-save")
        self.read_assessment("Assessment saved", "assessment-save")
        self.saved_assessment_time = self.read_timestamp("assessment", "assessment-save")
        self.mark("assessment-saved")
        self.click("Back to vacancy", "return-focus")
        self.return_focus(assess)
        self.mark("assessment-returned")

        self.prepare_packet(**({"first_fact": True} if first_fact else {}))
        return tuple(self.observations)

    def prepare_packet(self, *, first_fact=False):
        packet = self.manual_action("Prepare application packet", "packet-open-control")
        self.click(packet, "packet-open-control")
        try:
            self.expect("Review CV and cover letter", reason="packet-open-editor")
        except CheckFailure as failed:
            if failed.reason != "packet-open-editor":
                raise
            raise CheckFailure(opening_failure(self.snapshot())) from None
        if first_fact:
            def identity():
                self.observe("Application packet", GOAL, TITLE, self.listing_ref, ADDRESS, EMPLOYER, EXCERPT,
                             "Source unverified", "Entered manually", reason="first-fact-identity")
            def returned_identity(_rows, packet):
                require_return_evidence(packet, (GOAL, TITLE, self.listing_ref, ADDRESS, EMPLOYER, EXCERPT,
                                                 "Source unverified · Entered manually"), require)

            exercise_first_fact(self, identity, returned_identity, GOAL, TITLE, CONTRIBUTION, SOURCE, MOTIVATION,
                                self.mark, require)
        else:
            with form_observation(self):
                self.observe("Why are you applying?", reason="packet-motivation-question")
                self.toggle("Include " + CONTRIBUTION, "packet-fact-selection")
                self.type("Why are you applying?", MOTIVATION, "packet-motivation")
                self.toggle("I approve this motivation for the letter", "packet-motivation-approval")
                for label, reason in (("CV wording", "packet-cv-wording"),
                                      ("Cover letter wording", "packet-letter-wording")):
                    field = self.focus(label, ENTRIES, reason)
                    require(field["text"] == CONTRIBUTION, reason)
        self.click("Review CV and cover letter", "packet-preview-action")
        self.expect("Save reviewed version", reason="packet-preview-ready")
        self.read_packet(review=True, **({"first_fact": True} if first_fact else {}))
        self.mark("packet-reviewed")
        self.click("Save reviewed version", "packet-save-action")
        self.expect("Export Word documents", reason="packet-save-ready")
        self.read_packet(**({"first_fact": True} if first_fact else {}))
        self.saved_packet_time = self.read_timestamp("packet", "packet-save-timestamp")
        self.no_delivery()
        self.mark("packet-saved")
        self.click("Back to listing", "return-focus")
        self.return_focus(packet)
        self.mark("packet-returned")

    def reopen_and_export(self, expected_packet_time, *, first_fact=False):
        goal = re.compile(re.escape("Open goal, " + GOAL + ", ") + r"(?:Most recent goal|Last confirmed in this session)")
        self.click(goal, "goal-save")
        self.expect("Open agent session", reason="goal-save")
        self.observe(GOAL, "Saved on this device", reason="goal-save")
        self.mark("goal-reopened")

        self.click("Open agent session", "listing-review")
        self.type("Search terms for saved vacancies", TITLE, "listing-review")
        self.click("Search saved vacancies", "listing-review")
        inspect = "View saved listing for " + TITLE + ", entered manually"
        self.expect(inspect, reason="listing-review")
        self.observe("1 saved vacancy matched.", TITLE, EMPLOYER, reason="listing-review")
        self.no_delivery()
        self.mark("saved-search-complete")
        self.click(inspect, "listing-review")
        assess = self.manual_action("Assess for this goal", "listing-review")
        self.observe("Saved listing loaded.", GOAL, reason="listing-review")
        self.listing_details("listing-review")
        self.mark("manual-listing-inspected")

        self.click(assess, "reopen-assessment")
        history = re.compile("Open assessment from (" + STAMP + ")")
        row = self.expect(history, reason="reopen-assessment")
        saved_time = history.fullmatch(row["name"]).group(1)
        self.click(row["name"], "reopen-assessment")
        self.expect("Back to assessments", reason="reopen-assessment")
        self.read_assessment("Saved assessment", "reopen-assessment")
        self.saved_assessment_time = self.read_timestamp("assessment", "reopen-assessment")
        require(self.saved_assessment_time == saved_time, "reopen-assessment")
        self.mark("original-assessment-reopened")
        self.click("Back to vacancy", "return-focus")
        self.return_focus(assess)
        self.mark("assessment-returned")

        packet = self.manual_action("Prepare application packet", "reopen-packet-control")
        self.click(packet, "reopen-packet-control")
        require(re.fullmatch(STAMP, expected_packet_time) is not None, "reopen-packet-receipt-mismatch")
        label = "Open version 1 · " + expected_packet_time

        def exact_history(rows):
            return manual_history_row(rows, self.listing_ref, label)

        @contextmanager
        def history_reader(stage):
            try:
                yield
            except CheckFailure as failed:
                for detail in ("unavailable", *HISTORY_FAULTS):
                    if failed.args == ("packet-form-reader-" + detail,):
                        suffix = "" if detail == "unavailable" else "-" + detail
                        raise CheckFailure("reopen-packet-history-reader-" + stage + suffix) from None
                raise

        with form_observation(self, diagnostic=HISTORY_DIAGNOSTIC):
            with history_reader("discovery"):
                self.wait(exact_history, "reopen-packet-history")
            with history_reader("movement"):
                self.focus(label, BUTTONS, "reopen-packet-open", witness=exact_history)
            with history_reader("final"):
                rows = self.snapshot()
            chosen = exact_history(rows)
            require(chosen is not None and owns_keyboard(rows, chosen) and in_view(chosen, self.client()),
                    "reopen-packet-open")
            self.key("Return", "reopen-packet-open")
        self.expect("Export Word documents", reason="reopen-packet-ready")
        self.read_packet(**({"first_fact": True} if first_fact else {}))
        self.saved_packet_time = self.read_timestamp("packet", "reopen-packet-timestamp")
        require(self.saved_packet_time == expected_packet_time, "reopen-packet-receipt-mismatch")
        self.mark("original-packet-reopened")
        self.no_delivery()
        self.mark("delivery-controls-absent")

        self.click("Export Word documents", "packet-export-action")
        self.observe("Files saved on this device.", "CV:", "Cover letter:", reason="packet-export-scan",
                     missing_reasons=(("Files saved on this device.", "packet-export-confirmation"),
                                      ("CV:", "packet-export-cv"),
                                      ("Cover letter:", "packet-export-letter")))
        self.mark("word-export-confirmed")
        self.click("Back to listing", "return-focus")
        self.return_focus(packet)
        self.listing_details("return-focus")
        self.mark("packet-returned")
        self.click("Back to saved results", "return-focus")
        self.return_focus(inspect)
        self.mark("saved-result-returned")
        return tuple(self.observations)

    def close(self):
        require(not self.closed, "window-close")
        self.descendants.update(owned_descendants(self.process.pid))
        self.key("Alt+F4")
        try:
            require(self.process.wait(timeout=18) == 0, "window-close")
        except subprocess.TimeoutExpired:
            raise CheckFailure("window-close") from None
        deadline = time.monotonic() + 8
        while (not group_gone(self.process.pid) or not descendants_gone(self.descendants)) and time.monotonic() < deadline:
            time.sleep(0.1)
        require(group_gone(self.process.pid) and descendants_gone(self.descendants)
                and sha(self.image.read_bytes()) == self.digest, "window-close")
        self.closed = True
