"""Verify one synthetic Firefox delivery on the installed Today revision."""

from contextlib import contextmanager
import re

from installed_desktop_window import BUTTONS, DISCLOSURES, controls, in_view, text_values
from installed_firefox_popup import FirefoxSession
from installed_firefox_visit import (
    ADDRESS, EMPLOYER, EXCERPT, ODOO_GROUP, ODOO_SOURCE, PREPARE, TITLE, XPI,
    confirm_earlier_goal, fixture, odoo_listing_ready, paired, return_to_desktop, verify_closed, visit,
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


def today_inbox(rows):
    inbox = controls(rows, INBOX, BUTTONS)
    manual = controls(rows, "Listings", BUTTONS)
    if (len(inbox) == len(manual) == 1 and len(visible(rows, "Saved work", "heading")) == 1
            and visible(rows, INBOX_HELP) and inbox[0].get("description") == INBOX_HELP
            and visible(rows, MANUAL_HELP) and manual[0].get("description") == MANUAL_HELP):
        return inbox[0]
    return None


def focused_owner(rows, node, client):
    owners = [row for row in rows if "FOCUSED" in row["states"]
              and ("FOCUSABLE" in row["states"] or row["role"] in BUTTONS)
              and row["role"] not in ("scroll pane", "document web", "document frame")]
    return node is not None and len(owners) == 1 and owners[0] is node and in_view(node, client)


def return_to_inbox(window):
    window.wait(lambda rows: focused_owner(rows, today_inbox(rows), window.client()), "today-inbox-return")


def press(window, name, roles, reason, ready):
    chosen = window.focus(name, roles, reason)

    def guard():
        rows = window.snapshot()
        current = ready(rows)
        require(focused_owner(rows, current, window.client()), reason)
        require(chosen.get("native_button") is not None
                and chosen["native_button"] == current.get("native_button"), reason)

    window.key("Return", reason, before_dispatch=guard)
    return chosen["native_button"]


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


def later_goal_empty(window):
    reason = "goal-other-empty"
    later = re.compile(re.escape("Open goal, " + OTHER_GOAL + ", ")
                       + r"(?:Most recent goal|Last confirmed in this session)")
    window.click(later, reason)
    window.observe(OTHER_GOAL, "Saved on this device", reason=reason)
    window.wait(lambda rows: goal_shelves(rows, earlier=False)
                and not scoped_actions(rows) and not visible(rows, TITLE, "heading"), "today-saved-shelves")
    window.click("Back to Today", reason)
    window.wait(today_inbox, "today-inbox")


def reopen_original_listing(window, stamp):
    def shelf(rows, index, state):
        pair = goal_shelves(rows, earlier=True)
        if pair and state in pair[index]["states"]:
            return pair[index]
        return None

    window.wait(lambda rows: shelf(rows, 1, "COLLAPSED") and shelf(rows, 0, "COLLAPSED")
                and not scoped_actions(rows), "today-saved-shelves")
    manual_identity = press(window, MANUAL_EMPTY, DISCLOSURES, "today-manual-shelf",
          lambda rows: shelf(rows, 1, "COLLAPSED") if not scoped_actions(rows) else None)
    window.wait(lambda rows: shelf(rows, 1, "EXPANDED") and shelf(rows, 0, "COLLAPSED")
                and visible(rows, MANUAL_BODY) and not scoped_actions(rows)
                and not visible(rows, TITLE, "heading"), "today-manual-shelf")
    browser_identity = press(window, ODOO_GROUP, DISCLOSURES, "today-browser-shelf",
          lambda rows: shelf(rows, 0, "COLLAPSED") if shelf(rows, 1, "EXPANDED")
          and not scoped_actions(rows) else None)

    def opened(rows):
        browser = shelf(rows, 0, "EXPANDED")
        manual = shelf(rows, 1, "EXPANDED")
        return (browser and manual and browser.get("native_button") == browser_identity
                and manual.get("native_button") == manual_identity and visible(rows, MANUAL_BODY)
                and odoo_listing_ready(rows, stamp))

    window.wait(opened, "today-linked-evidence")
    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE, reason="today-linked-evidence")
    require(opened(window.snapshot()), "today-linked-evidence")


@contextmanager
def preserve_failure(manager, receipt):
    first = None
    try:
        with manager as resource:
            try:
                yield resource
            except Exception as failed:
                first = failed
                raise
    except Exception as failed:
        if first is not None and failed is not first:
            receipt["cleanupIncomplete"] = True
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
