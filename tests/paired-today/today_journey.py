"""Verify one synthetic Firefox delivery on the installed Today revision."""

from contextlib import contextmanager
import re

from installed_desktop_window import BUTTONS, DISCLOSURES, controls, in_view, text_values
from installed_firefox_popup import FirefoxSession
from installed_firefox_visit import (
    ADDRESS, EMPLOYER, EXCERPT, ODOO_GROUP, ODOO_SOURCE, PREPARE, TITLE, XPI,
    confirm_earlier_goal, fixture, odoo_listing_ready, paired, return_to_desktop, verify_closed, visible_values, visit,
)
from installed_inbox_check import FIREFOX_STEPS, require
from installed_inbox_receipts import GOAL, OTHER_GOAL
from installed_inbox_window import create_goal, earlier_goal

INBOX = "Browser inbox"
INBOX_HELP = "Check for a listing sent to this device. You choose whether to link it to a goal."
MANUAL_HELP = "Enter a vacancy or link one to a goal."
BROWSER_EMPTY = "From your browser, No browser listings linked to this goal."
MANUAL_EMPTY = "Entered manually, No manually entered listings linked to this goal."
MANUAL_BODY = "Add a listing manually, then choose this goal to link it."

STEPS = (
    "first-window", "two-goals-created", "first-window-closed", "fresh-goals-verified",
    "native-pairing-verified", "fixture-ready", "second-window", *FIREFOX_STEPS[:-1],
    "waiting-item-reviewed", "deferred-with-focus", "second-window-closed", "first-records-verified",
    "third-window", "pending-after-restart", "linked-to-earlier-goal", "third-window-closed",
    "only-owner-changed", "fourth-window", "newer-goal-empty", "original-listing-reopened",
    "fourth-window-closed", "original-records-unchanged", FIREFOX_STEPS[-1],
    "fixture-retired", "pairing-removed",
)
EXTRA_FAILURES = {
    "today-inbox", "today-inbox-return", "today-saved-shelves",
    "today-manual-shelf", "today-browser-shelf", "today-linked-evidence",
}


def visible(rows, phrase, role=None):
    return [row for row in rows if "VISIBLE" in row["states"]
            and (role is None or row["role"] == role) and phrase in text_values(row)]


def describes(node, expected):
    channels = node.get("description_channels")
    return (isinstance(channels, tuple) and len(channels) == 2 and expected in channels
            and all(value in ("", expected) for value in channels))


def today_inbox(rows):
    inbox = controls(rows, INBOX, BUTTONS)
    manual = controls(rows, "Listings", BUTTONS)
    if (len(inbox) == len(manual) == 1 and len(visible(rows, "Saved work", "heading")) == 1
            and len(visible(rows, "Today", "heading")) == 1
            and visible(rows, INBOX_HELP) and describes(inbox[0], INBOX_HELP)
            and visible(rows, MANUAL_HELP) and describes(manual[0], MANUAL_HELP)):
        return inbox[0]
    return None


def focused_owner(rows, node, client):
    owners = [row for row in rows if "FOCUSED" in row["states"]
              and ("FOCUSABLE" in row["states"] or row["role"] in BUTTONS)
              and row["role"] not in ("scroll pane", "document web", "document frame")]
    return node is not None and len(owners) == 1 and owners[0] is node and in_view(node, client)


def return_to_inbox(window):
    window.wait(lambda rows: focused_owner(rows, today_inbox(rows), window.client()), "today-inbox-return")


def indexed_path(row):
    path = row.get("path")
    if isinstance(path, tuple) and path and all(type(index) is int and index >= 0 for index in path):
        return path
    return None


def binding(row):
    return row.get("native_button"), indexed_path(row)


def press(window, name, roles, reason, ready):
    chosen = binding(window.focus(name, roles, reason))

    def guard():
        rows = window.snapshot()
        current = ready(rows)
        require(focused_owner(rows, current, window.client()), reason)
        require(chosen[0] is not None and chosen[1] is not None and chosen == binding(current), reason)

    window.key("Return", reason, before_dispatch=guard)
    return chosen


def waiting_item(window, stamp):
    window.wait(today_inbox, "today-inbox")
    press(window, INBOX, BUTTONS, "today-inbox", today_inbox)
    window.expect("Choose a goal", reason="inbox-review")
    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE,
                   "This listing is waiting for a goal.", reason="inbox-review")


def goal_shelves(rows, *, earlier):
    title, other = (GOAL, OTHER_GOAL) if earlier else (OTHER_GOAL, GOAL)
    if len(visible(rows, title, "heading")) != 1 or visible(rows, other, "heading"):
        return None
    browser = controls(rows, ODOO_GROUP if earlier else BROWSER_EMPTY, DISCLOSURES)
    manual = controls(rows, MANUAL_EMPTY, DISCLOSURES)
    if len(browser) == len(manual) == 1 and browser[0] is not manual[0]:
        return browser[0], manual[0]
    return None


def scoped_actions(rows):
    return [row for row in rows if row["role"] in BUTTONS and "VISIBLE" in row["states"]
            and row["name"].startswith(PREPARE + " for ")]



def owning_paths(rows, browser, manual):
    browser_path, manual_path = indexed_path(browser), indexed_path(manual)
    if browser_path is None or manual_path is None:
        return None
    browser_owner, manual_owner = browser_path[:-1], manual_path[:-1]
    if (not browser_owner or not manual_owner or browser_owner[:len(manual_owner)] == manual_owner
            or manual_owner[:len(browser_owner)] == browser_owner):
        return None
    for path in (browser_owner, manual_owner):
        if sum(indexed_path(row) == path for row in rows) != 1:
            return None
    return browser_owner, manual_owner



def manual_guidance(rows, manual_path):
    help_rows = visible(rows, MANUAL_BODY)
    return (len(help_rows) == 1
            and (indexed_path(help_rows[0]) or ())[:len(manual_path)] == manual_path)

def owns_evidence(rows, browser, manual, stamp):
    owners = owning_paths(rows, browser, manual)
    if owners is None:
        return False
    browser_path, manual_path = owners
    articles = [row for row in rows if "VISIBLE" in row["states"]
                and (row["role"] == "article" or row.get("article") is True)
                and (indexed_path(row) or ())[:len(browser_path)] == browser_path]
    if len(articles) != 1:
        return False
    article_path = indexed_path(articles[0])
    summary_path = indexed_path(browser)
    if article_path[:len(summary_path)] == summary_path or not manual_guidance(rows, manual_path):
        return False
    if article_path[:-1] != browser_path:
        if len(article_path) != len(browser_path) + 2:
            return False
        wrappers = [row for row in rows if indexed_path(row) == article_path[:-1]]
        if len(wrappers) != 1:
            return False
        wrapper = wrappers[0]
        if (wrapper["role"] not in {"section", "panel", "grouping", "filler"}
                or "VISIBLE" not in wrapper["states"]
                or wrapper["states"] & {"FOCUSABLE", "FOCUSED", "EDITABLE", "CHECKED", "SELECTED"}
                or wrapper.get("native_button") is not None):
            return False

    def owned_once(matches):
        if len(matches) != 1:
            return False
        path = indexed_path(matches[0])
        return (path is not None and len(path) > len(article_path) and path[:len(article_path)] == article_path
                and all(sum(indexed_path(row) == path[:depth] for row in rows) == 1
                        for depth in range(len(article_path), len(path) + 1)))

    return (owned_once(visible(rows, TITLE, "heading")) and owned_once(scoped_actions(rows))
            and all(owned_once([row for row in rows if fact in visible_values((row,))])
                    for fact in (EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE)))

def later_goal_empty(window):
    reason = "goal-other-empty"
    later = re.compile(re.escape("Open goal, " + OTHER_GOAL + ", ")
                       + r"(?:Most recent goal|Last confirmed in this session)")
    window.click(later, reason)
    window.observe(OTHER_GOAL, "Saved on this device", reason=reason)
    def empty(rows):
        pair = goal_shelves(rows, earlier=False)
        return (pair and owning_paths(rows, *pair)
                and not scoped_actions(rows) and not visible(rows, TITLE, "heading"))

    window.wait(empty, "today-saved-shelves")
    window.click("Back to Today", reason)
    window.wait(today_inbox, "today-inbox")


def reopen_original_listing(window, stamp):
    def shelf(rows, index, state):
        pair = goal_shelves(rows, earlier=True)
        if pair and owning_paths(rows, *pair) and state in pair[index]["states"]:
            return pair[index]
        return None

    window.wait(lambda rows: shelf(rows, 1, "COLLAPSED") and shelf(rows, 0, "COLLAPSED")
                and not scoped_actions(rows), "today-saved-shelves")
    manual_identity = press(window, MANUAL_EMPTY, DISCLOSURES, "today-manual-shelf",
          lambda rows: shelf(rows, 1, "COLLAPSED") if not scoped_actions(rows) else None)
    def manual_open(rows):
        manual = shelf(rows, 1, "EXPANDED")
        browser = shelf(rows, 0, "COLLAPSED")
        if (manual and browser and binding(manual) == manual_identity
                and manual_guidance(rows, indexed_path(manual)[:-1])
                and not scoped_actions(rows) and not visible(rows, TITLE, "heading")):
            return browser
        return None

    window.wait(manual_open, "today-manual-shelf")
    browser_identity = press(window, ODOO_GROUP, DISCLOSURES, "today-browser-shelf", manual_open)

    def opened(rows):
        browser = shelf(rows, 0, "EXPANDED")
        manual = shelf(rows, 1, "EXPANDED")
        return (browser and manual and binding(browser) == browser_identity and binding(manual) == manual_identity
                and odoo_listing_ready(rows, stamp) and owns_evidence(rows, browser, manual, stamp))

    window.wait(opened, "today-linked-evidence")
    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE, reason="today-linked-evidence")
    require(opened(window.snapshot()), "today-linked-evidence")


@contextmanager
def preserve_failure(manager, receipt):
    first = None
    entered = False
    try:
        with manager as resource:
            entered = True
            try:
                yield resource
            except Exception as failed:
                first = failed
                raise
    except Exception as failed:
        if entered and failed is not first:
            receipt["cleanupIncomplete"] = True
            if first is not None:
                raise first from None
        raise


@contextmanager
def retire_browser(browser):
    try:
        yield
    finally:
        browser.retire()


def prove_firefox(desktop, stage, firefox, home, workspace, receipt):
    steps = receipt["observations"]
    with visit(desktop, receipt, "first") as window:
        create_goal(window, GOAL)
        create_goal(window, OTHER_GOAL)
        steps.append("two-goals-created")
    goals, _ = verify_closed(workspace)
    steps.append("fresh-goals-verified")
    with preserve_failure(paired(home, workspace, receipt["package"]["receiverSha256"]), receipt):
        steps.append("native-pairing-verified")
        with preserve_failure(fixture(stage), receipt):
            steps.append("fixture-ready")
            browser = FirefoxSession(firefox, stage / XPI)
            with preserve_failure(retire_browser(browser), receipt):
                with visit(desktop, receipt, "second") as window:
                    try:
                        browser.start()
                        stamp = browser.send_once()
                        browser.dismiss_receipt()
                    finally:
                        steps.extend(browser.observations)
                        if "firefox-local-delivery-allowed" in browser.observations:
                            receipt["permissionReturn"] = browser.permission_return
                    require(browser.observations == list(FIREFOX_STEPS[:-1]), "firefox-handoff-state")
                    return_to_desktop(window)
                    waiting_item(window, stamp)
                    steps.append("waiting-item-reviewed")
                    window.click("Review later", "inbox-defer")
                    return_to_inbox(window)
                    steps.append("deferred-with-focus")
                _, original = verify_closed(workspace, goals, stamp)
                require(original is not None, "firefox-records")
                receipt["recordsSha256"] = original.records_sha256
                steps.append("first-records-verified")

                with visit(desktop, receipt, "third") as window:
                    waiting_item(window, stamp)
                    steps.append("pending-after-restart")
                    confirm_earlier_goal(window)
                    steps.append("linked-to-earlier-goal")
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append("only-owner-changed")

                with visit(desktop, receipt, "fourth") as window:
                    later_goal_empty(window)
                    steps.append("newer-goal-empty")
                    earlier_goal(window)
                    reopen_original_listing(window, stamp)
                    steps.append("original-listing-reopened")
                require(len(set(desktop.past_processes)) == 4 and len(desktop.past_processes) == 4,
                        "window-identity")
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append("original-records-unchanged")
                browser.close()
                require(browser.observations == list(FIREFOX_STEPS), "firefox-close")
                steps.append(FIREFOX_STEPS[-1])
        steps.append("fixture-retired")
    steps.append("pairing-removed")
