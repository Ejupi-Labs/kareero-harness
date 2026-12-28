"""Verify the installed return after one local receiver delivery, without a browser."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import sys

import installed_inbox_check as installed
from installed_inbox_check import CheckFailure, PIN_LENGTHS, exact_hex, require
from local_listing import (
    LOCAL_FAILURES, PRODUCT_REVISION, paired_local, protected_application_state, verify_local_closed,
)

PRODUCT_TREE = "d0bb0b4aaec9c61c6e50145b980a37d948da3a80"
SCHEMA = "installed-local-listing-return-v2"
STEPS = (
    "ordinary-account", "installed-package", "empty-workspace",
    "first-window", "two-goals-created", "first-window-closed", "fresh-goals-verified",
    "native-pairing-verified", "second-window", "local-receipt-confirmed",
    "waiting-item-reviewed", "deferred-with-focus", "second-window-closed", "first-records-verified",
    "third-window", "pending-after-restart", "linked-to-earlier-goal", "third-window-closed",
    "only-owner-changed", "fourth-window", "newer-goal-empty", "original-listing-reopened",
    "assessment-opened", "assessment-returned", "packet-opened", "packet-returned",
    "fourth-window-closed", "original-records-unchanged", "pairing-removed", "scope-retired",
)
WINDOWS = ("first-window", "second-window", "third-window", "fourth-window")
SHELF_FAILURES = {
    'today-inbox': {'local-receipt-confirmed', 'third-window', 'fourth-window'},
    'today-inbox-return': {'waiting-item-reviewed'},
    'today-saved-shelves': {'fourth-window', 'newer-goal-empty'},
    'today-manual-shelf': {'newer-goal-empty'},
    'today-browser-shelf': {'newer-goal-empty'},
    'today-linked-evidence': {'newer-goal-empty'},
    'today-linked-evidence-owner': {'newer-goal-empty'},
    'today-linked-evidence-state': {'newer-goal-empty'},
    'today-manual-shelf-guidance': {'newer-goal-empty'},
    'today-manual-shelf-owner': {'newer-goal-empty'},
    'today-manual-shelf-state': {'newer-goal-empty'},
    'today-saved-shelves-browser-open': {'newer-goal-empty'},
    'today-saved-shelves-browser-conflict': {'newer-goal-empty'},
    'today-saved-shelves-browser-missing': {'newer-goal-empty'},
    'today-saved-shelves-manual-open': {'newer-goal-empty'},
    'today-saved-shelves-manual-conflict': {'newer-goal-empty'},
    'today-saved-shelves-manual-missing': {'newer-goal-empty'},
    'today-saved-shelves-browser-state': {'newer-goal-empty'},
    'today-saved-shelves-browser-summary': {'newer-goal-empty'},
    'today-saved-shelves-early-content': {'newer-goal-empty'},
    'today-saved-shelves-goal': {'newer-goal-empty'},
    'today-saved-shelves-manual-state': {'newer-goal-empty'},
    'today-saved-shelves-manual-summary': {'newer-goal-empty'},
    'today-saved-shelves-owner': {'newer-goal-empty'},
}
LOCAL_MANUAL_FAILURE_AT = {
    'today-manual-shelf-guidance-missing': {'newer-goal-empty'},
    'today-manual-shelf-guidance-duplicate': {'newer-goal-empty'},
    'today-manual-shelf-guidance-owner': {'newer-goal-empty'},
    'today-manual-shelf-browser-exposed': {'newer-goal-empty'},
    'today-manual-shelf-browser-early': {'newer-goal-empty'},
}
COLD = {"first-window-closed", "second-window-closed", "third-window-closed", "fourth-window-closed"}
FAILURE_AT = {
    **SHELF_FAILURES,
    **LOCAL_MANUAL_FAILURE_AT,
    "account-preflight": {None}, "package-verification": {"ordinary-account"},
    "occupied-workspace": {"installed-package"},
    "local-listing-scope": {"fresh-goals-verified"},
    "local-listing-preexisting": {"fresh-goals-verified"},
    "local-listing-registration": {"fresh-goals-verified", "second-window"},
    "local-listing-send-spent": {"second-window"}, "local-listing-submit": {"second-window"},
    "local-listing-status": {"second-window"}, "local-listing-cleanup": {"original-records-unchanged"},
    "local-listing-records": COLD, "local-listing-record-drift": COLD,
    "local-listing-protected-drift": {"only-owner-changed", "fourth-window-closed"},
    "today-assessment-open": {"original-listing-reopened"},
    "today-assessment-return": {"assessment-opened"},
    "today-packet-open": {"assessment-returned"},
    "today-packet-return": {"packet-opened"},
    "goal-save": {"first-window"}, "inbox-review": {"local-receipt-confirmed", "third-window"},
    "inbox-defer": {"waiting-item-reviewed"}, "inbox-link": {"pending-after-restart"},
    "goal-other-empty": {"fourth-window"}, "goal-earlier": {"newer-goal-empty"},
}
GENERAL = {"session-start", "window-start", "window-identity", "control-unavailable",
           "accessibility-unavailable", "window-close", "scope-retirement", "unexpected-failure"}
FAILURES = GENERAL | set(FAILURE_AT)


def new_result(pins):
    return dict(schema=SCHEMA, package=dict(pins), observations=[], viewports=[], recordsSha256=None,
                cleanupIncomplete=False, cleanupOwners=[], outcome="FAIL", reason="unexpected-failure")


def correct_package(pins):
    return (type(pins) is dict and pins.keys() == PIN_LENGTHS.keys()
            and all(exact_hex(pins[key], size) for key, size in PIN_LENGTHS.items())
            and pins["sourceRevision"] == PRODUCT_REVISION and pins["tree"] == PRODUCT_TREE)


def validate(value, pins, status):
    if (type(status) is not int or status != 0 or not correct_package(pins) or type(value) is not dict
            or value.keys() != new_result(pins).keys() or value["package"] != pins or value["schema"] != SCHEMA):
        return None
    steps, views, records = value["observations"], value["viewports"], value["recordsSha256"]
    owners, incomplete = value["cleanupOwners"], value["cleanupIncomplete"]
    if (type(steps) is not list or steps != list(STEPS[:len(steps)]) or type(views) is not list
            or len(views) != sum(name in steps for name in WINDOWS)
            or not all(type(v) is dict and v == {"width": 960, "height": 700}
                       and all(type(n) is int for n in v.values()) for v in views)):
        return None
    if "first-records-verified" in steps:
        if not exact_hex(records, 64):
            return None
    elif records is not None:
        return None
    allowed = set()
    if "empty-workspace" in steps and "scope-retired" not in steps:
        allowed.update(("manager", "desktop"))
    if "fresh-goals-verified" in steps and "pairing-removed" not in steps:
        allowed.add("pairing")
    if (type(owners) is not list or type(incomplete) is not bool or bool(owners) != incomplete
            or not all(type(owner) is str and owner in allowed for owner in owners) or len(set(owners)) != len(owners)):
        return None
    reason = value["reason"]
    if value["outcome"] == "PASS":
        return value if tuple(steps) == STEPS and reason == "complete" and not incomplete else None
    if (value["outcome"] != "FAIL" or len(steps) >= len(STEPS) or type(reason) is not str or reason not in FAILURES
            or reason in FAILURE_AT and (steps[-1] if steps else None) not in FAILURE_AT[reason]
            or reason == "local-listing-cleanup" and "pairing" not in owners):
        return None
    return value


@contextmanager
def registration(home, workspace, receipt):
    try:
        with paired_local(home, workspace, receipt["package"]["receiverSha256"]) as send:
            yield send
    except Exception as failure:
        if getattr(failure, "cleanup_incomplete", False):
            receipt["cleanupIncomplete"] = True
            receipt["cleanupOwners"].append("pairing")
        raise


def descends(path, parent):
    return path is not None and len(path) > len(parent) and path[:len(parent)] == parent


def action_binding(node, journey):
    path = journey.indexed_path(node)
    owner = node.get("native_owner")
    if (path is not None and owner is not None and node["role"] in journey.BUTTONS
            and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]):
        return path, owner, node["role"], node["name"]
    return None


def press_local_action(window, name, reason, ready, journey):
    chosen = action_binding(window.focus(name, journey.BUTTONS, reason), journey)
    require(chosen is not None and chosen[3] == name, reason)

    def guard():
        rows = window.snapshot()
        current = ready(rows)
        require(journey.focused_owner(rows, current, window.client())
                and action_binding(current, journey) == chosen, reason)

    window.key("Return", reason, before_dispatch=guard)


def destination(rows, browser, stamp, receipt_id, route, journey):
    """Bind the loaded child reader, provenance and Back to one indexed Browser owner."""
    title, back_name = (("Assess for this goal", "Back to vacancy") if route == "assessment"
                        else ("Application packet", "Back to listing"))
    headings = journey.visible(rows, title, "heading")
    actions = journey.controls(rows, back_name, journey.BUTTONS)
    if len(headings) != 1 or len(actions) != 1:
        return None
    heading, back = headings[0], actions[0]
    back_binding = action_binding(back, journey)
    if back_binding is None:
        return None
    browser_path = journey.indexed_path(browser)
    paths = [journey.indexed_path(node) for node in (heading, back)]
    if not browser_path or any(not descends(path, browser_path[:-1]) or
                               path[:len(browser_path)] == browser_path for path in paths):
        return None
    first, second = paths
    common = first[:next((i for i, (left, right) in enumerate(zip(first, second))
                          if left != right), min(len(first), len(second)))]
    if not descends(common, browser_path[:-1]) or not all(descends(path, common) for path in paths):
        return None
    owners = [row for row in rows if journey.indexed_path(row) == common]
    if (len(owners) != 1 or "VISIBLE" not in owners[0]["states"] or
            owners[0].get("native_owner") is None):
        return None
    owned = [row for row in rows if descends(journey.indexed_path(row), common)]
    owned_paths = [journey.indexed_path(row) for row in owned]
    if (len(owned_paths) != len(set(owned_paths)) or any(
            path[:depth] not in owned_paths for path in owned_paths
            for depth in range(len(common) + 1, len(path)))):
        return None

    def shows(*alternatives, role=None):
        return any(journey.visible(owned, text, role) for text in alternatives)

    if route == "assessment":
        def field(term, expected):
            terms = [row for row in journey.visible(owned, term)
                     if row["role"] in ("description term", "term")]
            if len(terms) != 1:
                return False
            path = journey.indexed_path(terms[0])
            next_path = (*path[:-1], path[-1] + 1)
            values = [row for row in owned if journey.indexed_path(row) == next_path
                      and row["role"] in ("description value", "definition") and "VISIBLE" in row["states"]]
            if len(values) != 1:
                return False
            value = values[0]
            direct = {value["name"], value["text"]} - {""}
            if direct:
                return direct == {expected}
            children = [row for row in owned if descends(journey.indexed_path(row), next_path)]
            return len(journey.visible(children, expected)) == 1

        if not (shows("Original posting for this assessment") and
                all(field(term, value) for term, value in (
                    ("Goal", journey.GOAL), ("Vacancy", journey.TITLE), ("Employer", journey.EMPLOYER),
                    ("Browser source", "odoo-recruitment"), ("Original listing", journey.ADDRESS),
                    ("Read in the browser", stamp))) and not shows("Could not open the saved posting for review.")):
            return None
    else:
        if not (shows(journey.GOAL + " · Browser") and shows(journey.TITLE, role="heading")
                and (shows(journey.EMPLOYER + " · Captured " + stamp)
                     or shows(journey.EMPLOYER + " · Captured") and shows(stamp))
                and (shows("Receipt " + receipt_id) or shows("Receipt") and shows(receipt_id))):
            return None
    return back, (common, owners[0]["native_owner"], back_binding)


def open_saved_readers(window, delivery, mark, journey):
    """Deliberately open and leave each read-only reader on the fourth launch."""
    initial = window.snapshot()
    pair = journey.goal_shelves(initial, earlier=True)
    shelves = journey.shelf_bindings(initial, *pair) if pair else None
    require(shelves is not None, "today-assessment-open")

    def current_shelves(rows):
        pair = journey.goal_shelves(rows, earlier=True)
        if (pair and journey.shelf_bindings(rows, *pair) == shelves
                and all(journey.disclosure_state(rows, summary) == "open" for summary in pair)
                and journey.manual_guidance(rows, pair[1])):
            return pair
        return None

    def article(rows):
        pair = current_shelves(rows)
        if pair and journey.odoo_listing_ready(rows, delivery.stamp):
            return journey.evidence_binding(rows, *pair, delivery.stamp, both_actions=True)
        return None

    initial_article = article(initial)
    require(initial_article is not None, "today-assessment-open")
    for route, label, name, index in (
            ("assessment", journey.ASSESS, "Back to vacancy", 0),
            ("packet", journey.PREPARE, "Back to listing", 1)):
        template = initial_article[1][index][3]
        require(template.startswith(label + " for "), "today-" + route + "-open")

        def opener(rows, *, pinned=None):
            proven = article(rows)
            if (not proven or pinned is not None and proven != pinned or
                    [action[3] for action in proven[1]] != [action[3] for action in initial_article[1]]):
                return None
            path, owner, role, action_name = proven[1][index]
            matches = [row for row in journey.controls(rows, action_name, journey.BUTTONS)
                       if journey.indexed_path(row) == path and row.get("native_owner") == owner and row["role"] == role]
            return matches[0] if len(matches) == 1 else None

        opening = "today-" + route + "-open"
        returning = "today-" + route + "-return"
        pinned_article = initial_article
        press_local_action(window, template, opening, lambda rows: opener(rows, pinned=pinned_article), journey)

        def loaded(rows):
            pair = current_shelves(rows)
            if not pair or any(node["role"] != "heading"
                               for action in (journey.ASSESS, journey.PREPARE)
                               for node in journey.browser_action_rows(rows, action, visible_only=True)):
                return None
            return destination(rows, pair[0], delivery.stamp, delivery.receipt_id, route, journey)

        arrived = window.wait(loaded, opening)
        accepted = loaded(arrived)
        require(accepted is not None, opening)
        mark(route + "-opened")
        back_binding = accepted[1]

        def back_control(rows):
            ready = loaded(rows)
            return ready[0] if ready and ready[1] == back_binding else None

        press_local_action(window, name, returning, back_control, journey)
        returned = window.wait(lambda rows: journey.focused_owner(rows, opener(rows), window.client()), returning)
        initial_article = article(returned)
        require(initial_article is not None, returning)
        mark(route + "-returned")


def prove_return(desktop, home, workspace, receipt, journey):
    steps = receipt["observations"]
    with journey.visit(desktop, receipt, "first") as window:
        journey.create_goal(window, journey.GOAL)
        journey.create_goal(window, journey.OTHER_GOAL)
        steps.append("two-goals-created")
    goals, _ = verify_local_closed(workspace)
    steps.append("fresh-goals-verified")
    with registration(home, workspace, receipt) as send:
        steps.append("native-pairing-verified")
        with journey.visit(desktop, receipt, "second") as window:
            delivery = send()
            steps.append("local-receipt-confirmed")
            journey.waiting_item(window, delivery.stamp)
            steps.append("waiting-item-reviewed")
            window.click("Review later", "inbox-defer")
            journey.return_to_inbox(window)
            steps.append("deferred-with-focus")
        _, original = verify_local_closed(workspace, goals, delivery)
        require(original is not None, "local-listing-records")
        receipt["recordsSha256"] = original.records_sha256
        steps.append("first-records-verified")

        with journey.visit(desktop, receipt, "third") as window:
            journey.waiting_item(window, delivery.stamp)
            steps.append("pending-after-restart")
            journey.confirm_earlier_goal(window)
            steps.append("linked-to-earlier-goal")
        verify_local_closed(workspace, goals, delivery, linked=True, expected=original)
        steps.append("only-owner-changed")
        protected = protected_application_state(workspace)
        with journey.visit(desktop, receipt, "fourth") as window:
            journey.later_goal_empty(window, delivery.stamp)
            steps.append("newer-goal-empty")
            journey.earlier_goal(window)
            journey.reopen_original_listing(window, delivery.stamp, local_diagnostics=True)
            steps.append("original-listing-reopened")
            open_saved_readers(window, delivery, steps.append, journey)
        require(len(set(desktop.past_processes)) == len(desktop.past_processes) == 4, "window-identity")
        verify_local_closed(workspace, goals, delivery, linked=True, expected=original)
        require(protected_application_state(workspace) == protected, "local-listing-protected-drift")
        steps.append("original-records-unchanged")
    steps.append("pairing-removed")


def run_visit(args, pins, receipt):
    from installed_desktop_window import Desktop
    import today_journey as journey

    require(set(SHELF_FAILURES) == journey.EXTRA_FAILURES
            and set(LOCAL_MANUAL_FAILURE_AT) == journey.LOCAL_MANUAL_FAILURES
            and LOCAL_FAILURES <= FAILURE_AT.keys())
    steps = receipt["observations"]
    home = installed.account_preflight()
    steps.append("ordinary-account")
    try:
        launcher, _ = installed.install_package(args, home, pins)
    except Exception:
        raise CheckFailure("package-verification") from None
    steps.append("installed-package")
    workspace = Path(os.environ["XDG_DATA_HOME"]) / installed.APPLICATION
    config = Path(os.environ["XDG_CONFIG_HOME"]) / installed.APPLICATION
    require(not os.path.lexists(config) and not os.path.lexists(workspace), "occupied-workspace")
    steps.append("empty-workspace")
    desktop = Desktop(launcher, pins["desktopSha256"])
    try:
        with desktop:
            prove_return(desktop, home, workspace, receipt, journey)
    finally:
        if desktop.cleanup_incomplete:
            receipt["cleanupIncomplete"] = True
            receipt["cleanupOwners"].extend(desktop.cleanup_owners)
    require(not receipt["cleanupIncomplete"], "scope-retirement")
    steps.append("scope-retired")
    receipt.update(outcome="PASS", reason="complete")


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for pin in PIN_LENGTHS:
        parser.add_argument("--" + pin, required=True)
    tasks = parser.add_subparsers(dest="action", required=True)
    run = tasks.add_parser("run")
    run.add_argument("archive", type=Path)
    run.add_argument("package_receipt", type=Path)
    tasks.add_parser("recover")
    summary = tasks.add_parser("summarize")
    summary.add_argument("result", type=Path)
    summary.add_argument("status", type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not correct_package(pins):
        return 2
    if args.action == "summarize":
        result = None
        try:
            raw = installed.bounded_bytes(args.result, installed.MAX_OUTPUT)
            result = validate(installed.read_json(raw), pins, args.status)
        except Exception:
            pass
        print(json.dumps(result or {"outcome": "INCOMPLETE", "reason": "carrier-incomplete"}, sort_keys=True))
        return 0 if installed.accepted(result) else 1
    if args.action == "recover":
        try:
            result = validate(installed.read_private_result(installed.registered_home()), pins, 0)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_result(pins)
    try:
        run_visit(args, pins, receipt)
    except CheckFailure as failed:
        if type(failed.reason) is str and failed.reason in FAILURES:
            receipt["reason"] = failed.reason
    except Exception:
        receipt["reason"] = "unexpected-failure"
    try:
        require(validate(receipt, pins, 0) is not None)
        installed.write_private_result(installed.registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
