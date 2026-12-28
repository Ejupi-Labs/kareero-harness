"""Verify one synthetic Firefox delivery on the installed Today revision."""

from contextlib import contextmanager
import re

from installed_desktop_window import BUTTONS, DISCLOSURES, controls, in_view, text_values
from installed_firefox_popup import FirefoxSession
from installed_firefox_visit import (
    ADDRESS, EMPLOYER, EXCERPT, ODOO_GROUP, ODOO_SOURCE, PREPARE, TITLE, XPI,
    confirm_earlier_goal, fixture, odoo_listing_ready, odoo_saved_action, paired, return_to_desktop, verify_closed, visible_values, visit,
)
from installed_inbox_check import CheckFailure, FIREFOX_STEPS, require
from installed_inbox_receipts import GOAL, OTHER_GOAL
from installed_inbox_window import create_goal, earlier_goal

ASSESS = "Assess for this goal"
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
    "today-saved-shelves-goal", "today-saved-shelves-owner",
    "today-saved-shelves-browser-summary", "today-saved-shelves-manual-summary",
    "today-saved-shelves-browser-state", "today-saved-shelves-manual-state",
    "today-saved-shelves-browser-open",
    "today-saved-shelves-browser-conflict",
    "today-saved-shelves-browser-missing",
    "today-saved-shelves-manual-open",
    "today-saved-shelves-manual-conflict",
    "today-saved-shelves-manual-missing",
    "today-saved-shelves-early-content", "today-manual-shelf-owner",
    "today-manual-shelf-state", "today-manual-shelf-guidance",
    "today-linked-evidence-owner", "today-linked-evidence-state",
}

LOCAL_MANUAL_FAILURES = frozenset({
    "today-manual-shelf-guidance-missing",
    "today-manual-shelf-guidance-duplicate",
    "today-manual-shelf-guidance-owner",
    "today-manual-shelf-browser-exposed",
    "today-manual-shelf-browser-early",
})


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



def browser_action_rows(rows, label, *, visible_only=False):
    return [row for row in rows
            if (not visible_only or "VISIBLE" in row["states"])
            and (row["name"] == label or row["name"].startswith(label + " for "))]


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



def manual_guidance_issue(rows, manual):
    help_rows = visible(rows, MANUAL_BODY)
    if not help_rows:
        return "today-manual-shelf-guidance-missing"
    if len(help_rows) != 1:
        return "today-manual-shelf-guidance-duplicate"
    summary_path = indexed_path(manual)
    owner = summary_path[:-1]
    path = indexed_path(help_rows[0])
    if (path is not None and len(path) > len(owner) and path[:len(owner)] == owner
            and path[:len(summary_path)] != summary_path
            and all(sum(indexed_path(row) == path[:depth] for row in rows) == 1
                    for depth in range(len(owner), len(path) + 1))):
        return None
    return "today-manual-shelf-guidance-owner"


def manual_guidance(rows, manual):
    return manual_guidance_issue(rows, manual) is None


def evidence_binding(rows, browser, manual, stamp, *, both_actions=False):
    owners = owning_paths(rows, browser, manual)
    if owners is None:
        return None
    browser_path, _ = owners
    articles = [row for row in rows if "VISIBLE" in row["states"]
                and (row["role"] == "article" or row.get("article") is True)
                and (indexed_path(row) or ())[:len(browser_path)] == browser_path]
    if len(articles) != 1 or "DEFUNCT" in articles[0]["states"]:
        return None
    article_path = indexed_path(articles[0])
    summary_path = indexed_path(browser)
    if article_path[:len(summary_path)] == summary_path or not manual_guidance(rows, manual):
        return None
    if article_path[:-1] != browser_path:
        if len(article_path) != len(browser_path) + 2:
            return None
        wrappers = [row for row in rows if indexed_path(row) == article_path[:-1]]
        if len(wrappers) != 1:
            return None
        wrapper = wrappers[0]
        if (wrapper["role"] not in {"section", "panel", "grouping", "filler"}
                or "VISIBLE" not in wrapper["states"]
                or wrapper["states"] & {"FOCUSABLE", "FOCUSED", "EDITABLE", "CHECKED", "SELECTED"}
                or wrapper.get("native_button") is not None):
            return None

    def owned_once(matches):
        if len(matches) != 1:
            return None
        path = indexed_path(matches[0])
        return (path is not None and len(path) > len(article_path) and path[:len(article_path)] == article_path
                and all(sum(indexed_path(row) == path[:depth] for row in rows) == 1
                        for depth in range(len(article_path), len(path) + 1)))

    if (not owned_once(visible(rows, TITLE, "heading")) or not owned_once(scoped_actions(rows))
            or not all(owned_once([row for row in rows if fact in visible_values((row,))])
                       for fact in (EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE))):
        return None

    article = article_path, articles[0].get("native_article")
    if not both_actions:
        return article

    assess = browser_action_rows(rows, ASSESS)
    prepare = browser_action_rows(rows, PREPARE)
    if not owned_once(assess) or not owned_once(prepare):
        return None
    assess, prepare = assess[0], prepare[0]
    if (not odoo_saved_action().fullmatch(prepare["name"])
            or any(control["role"] not in BUTTONS or "DEFUNCT" in control["states"]
                   or not {"VISIBLE", "ENABLED", "SENSITIVE"} <= control["states"]
                   for control in (assess, prepare))):
        return None
    # The unchanged Firefox reader checks the captured timestamp independently.
    # Here the accessible name of each control must use its own visible caption.
    caption = prepare["name"].removeprefix(f"{PREPARE} for {TITLE}, from your browser, ")
    if (assess["name"] != f"{ASSESS} for {TITLE}, from your browser, {caption}"
            or not owned_once(visible(rows, caption))):
        return None
    handles = [article[1], assess.get("native_owner"), prepare.get("native_owner")]
    if any(handle is None or handle in handles[:index] for index, handle in enumerate(handles)):
        return None
    return article, tuple((indexed_path(control), control["native_owner"], control["role"], control["name"])
                          for control in (assess, prepare))


def early_listing(rows, stamp):
    facts = {TITLE, EMPLOYER, ADDRESS, EXCERPT, ODOO_SOURCE, stamp}
    return bool(facts.intersection(visible_values(rows)) or any(
        browser_action_rows(rows, label, visible_only=True) for label in (ASSESS, PREPARE)))


def later_goal_empty(window, stamp):
    reason = "goal-other-empty"
    later = re.compile(re.escape("Open goal, " + OTHER_GOAL + ", ")
                       + r"(?:Most recent goal|Last confirmed in this session)")
    window.click(later, reason)
    window.observe(OTHER_GOAL, "Saved on this device", reason=reason)
    def empty(rows):
        pair = goal_shelves(rows, earlier=False)
        return (pair and owning_paths(rows, *pair)
                and not early_listing(rows, stamp))

    window.wait(empty, "today-saved-shelves")
    window.click("Back to Today", reason)
    window.wait(today_inbox, "today-inbox")


def disclosure_owner(rows, summary):
    path = indexed_path(summary)
    if path is None or sum(indexed_path(row) == path for row in rows) != 1:
        return None
    parents = [row for row in rows if indexed_path(row) == path[:-1]]
    if len(parents) != 1:
        return None
    owner = parents[0]
    if (owner.get("native_owner") is None or owner.get("conflicting_details")
            or "VISIBLE" not in owner["states"] or owner["states"] & {"EDITABLE", "DEFUNCT"}):
        return None
    if any(row is not summary and row.get("summary") and (child := indexed_path(row)) is not None
           and child[:-1] == path[:-1] for row in rows):
        return None
    return owner


def shelf_bindings(rows, browser, manual):
    if owning_paths(rows, browser, manual) is None:
        return None
    pair = browser, manual
    owners = tuple(disclosure_owner(rows, summary) for summary in pair)
    if any(owner is None for owner in owners):
        return None
    handles = [summary.get("native_button") for summary in pair] + [owner["native_owner"] for owner in owners]
    if any(handle is None or handle in handles[:index] for index, handle in enumerate(handles)):
        return None
    return tuple((binding(summary), owner["native_owner"], owner["role"], owner.get("details", False))
                 for summary, owner in zip(pair, owners))


def disclosure_state(rows, summary):
    owner = disclosure_owner(rows, summary)
    if owner is None:
        return "missing"
    states = summary["states"]
    observed = states | owner["states"]
    if {"EXPANDED", "COLLAPSED"} <= observed:
        return "conflict"
    if owner.get("details"):
        states = observed
    if "EXPANDED" in states:
        return "open"
    if "EXPANDED" in observed:
        return "conflict"
    if states & {"COLLAPSED", "EXPANDABLE"}:
        return "closed"
    return "missing"


def exposed_body(rows, summary):
    path = indexed_path(summary)
    owner = path[:-1]
    return any("VISIBLE" in row["states"] and len(current) > len(owner)
               and current[:len(owner)] == owner and current[:len(path)] != path
               for row in rows if (current := indexed_path(row)) is not None)


def wait_for_check(window, check, fallback):
    timed_out = object()
    issue = None

    def ready(rows):
        nonlocal issue
        issue = check(rows)
        return issue is None

    try:
        return window.wait(ready, timed_out)
    except CheckFailure as failed:
        if failed.reason is not timed_out:
            raise
        raise CheckFailure(issue or fallback) from None


def reopen_original_listing(window, stamp, *, local_diagnostics=False):
    def initial_check(rows):
        if len(visible(rows, GOAL, "heading")) != 1 or visible(rows, OTHER_GOAL, "heading"):
            return "today-saved-shelves-goal"
        for label, reason in ((ODOO_GROUP, "today-saved-shelves-browser-summary"),
                              (MANUAL_EMPTY, "today-saved-shelves-manual-summary")):
            matches = controls(rows, label, DISCLOSURES)
            if len(matches) != 1 or "FOCUSABLE" not in matches[0]["states"]:
                return reason
        browser, manual = goal_shelves(rows, earlier=True)
        if shelf_bindings(rows, browser, manual) is None:
            return "today-saved-shelves-owner"
        for name, summary in (("browser", browser), ("manual", manual)):
            state = disclosure_state(rows, summary)
            if state != "closed":
                return f"today-saved-shelves-{name}-{state}"
        if early_listing(rows, stamp) or exposed_body(rows, browser) or exposed_body(rows, manual):
            return "today-saved-shelves-early-content"
        return None

    original_rows = wait_for_check(window, initial_check, "today-saved-shelves")
    original_browser, original_manual = goal_shelves(original_rows, earlier=True)
    original_bindings = shelf_bindings(original_rows, original_browser, original_manual)

    def same_shelves(rows):
        pair = goal_shelves(rows, earlier=True)
        if (pair and shelf_bindings(rows, *pair) == original_bindings
                and all("FOCUSABLE" in summary["states"] for summary in pair)):
            return pair
        return None

    def before_manual(rows):
        pair = same_shelves(rows)
        return pair[1] if pair and initial_check(rows) is None else None

    press(window, MANUAL_EMPTY, DISCLOSURES, "today-manual-shelf", before_manual)

    def manual_check(rows):
        pair = same_shelves(rows)
        if not pair:
            return "today-manual-shelf-owner"
        browser, manual = pair
        if disclosure_state(rows, manual) != "open" or disclosure_state(rows, browser) != "closed":
            return "today-manual-shelf-state"
        issue = manual_guidance_issue(rows, manual)
        if issue is None and exposed_body(rows, browser):
            issue = "today-manual-shelf-browser-exposed"
        if issue is None and early_listing(rows, stamp):
            issue = "today-manual-shelf-browser-early"
        if issue is not None and not local_diagnostics:
            return "today-manual-shelf-guidance"
        return issue

    wait_for_check(window, manual_check, "today-manual-shelf")

    def before_browser(rows):
        return same_shelves(rows)[0] if manual_check(rows) is None else None

    press(window, ODOO_GROUP, DISCLOSURES, "today-browser-shelf", before_browser)

    def linked_binding(rows, browser, manual):
        return evidence_binding(rows, browser, manual, stamp, both_actions=True)

    def linked_check(rows):
        pair = same_shelves(rows)
        if not pair:
            return "today-linked-evidence-owner"
        browser, manual = pair
        if disclosure_state(rows, browser) != "open" or disclosure_state(rows, manual) != "open":
            return "today-linked-evidence-state"
        if not odoo_listing_ready(rows, stamp) or linked_binding(rows, browser, manual) is None:
            return "today-linked-evidence"
        return None

    opened_rows = wait_for_check(window, linked_check, "today-linked-evidence")
    original_article = linked_binding(opened_rows, *same_shelves(opened_rows))
    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE, reason="today-linked-evidence")
    final_rows = window.snapshot()
    issue = linked_check(final_rows)
    require(issue is None, issue)
    require(linked_binding(final_rows, *same_shelves(final_rows)) == original_article,
            "today-linked-evidence-owner")


@contextmanager
def preserve_failure(manager, receipt, owner):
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
            owners = receipt.setdefault("cleanupOwners", [])
            if owner not in owners:
                owners.append(owner)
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
    with preserve_failure(paired(home, workspace, receipt["package"]["receiverSha256"]), receipt, "pairing"):
        steps.append("native-pairing-verified")
        with preserve_failure(fixture(stage), receipt, "fixture"):
            steps.append("fixture-ready")
            browser = FirefoxSession(firefox, stage / XPI)
            with preserve_failure(retire_browser(browser), receipt, "browser"):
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
                    later_goal_empty(window, stamp)
                    steps.append("newer-goal-empty")
                    earlier_goal(window)
                    reopen_original_listing(window, stamp)
                    steps.append("original-listing-reopened")
                require(len(set(desktop.past_processes)) == 4 and len(desktop.past_processes) == 4,
                        "window-identity")
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append("original-records-unchanged")
                try:
                    browser.close()
                finally:
                    receipt["sharedNotice"] = browser.shared_notice
                require(browser.observations == list(FIREFOX_STEPS), "firefox-close")
                steps.append(FIREFOX_STEPS[-1])
        steps.append("fixture-retired")
    steps.append("pairing-removed")


def shared_notice_detail(rows, unknown, viewport):
    """Describe only the disputed branches from the already rejected native snapshot."""
    from installed_firefox_popup import VISIBLE, descends, permission_interactive, quit_contains

    details = set()
    for notice in unknown:
        branch = [row for row in rows if row is notice or descends(row, notice)]
        if (not branch or any(row.get("permission_marks_complete") is not True
                              or row.get("permission_attributes") not in ("complete-marked", "complete-unmarked")
                              for row in branch)):
            return "ambiguous"
        # For this particular refusal, complete geometry means that the
        # presentation checker found conflicting words, controls or bounds.
        if all(row.get("rect") is not None and quit_contains(row, {"rect": viewport}) for row in branch):
            return "ambiguous"
        marks = set().union(*(row.get("permission_marks", ()) for row in branch))
        actions = marks & {"button-host", "allow", "deny", "inner-button"}
        text = marks & {"caption", "description", "list-item"}
        if not marks or marks != actions | text or any(
                {"allow", "deny"} <= set(row.get("permission_marks", ())) for row in branch):
            return "ambiguous"
        kind = "mixed" if actions and text else "actions" if actions else "text"
        if any(permission_interactive(row) or "ACTIVE" in row["states"] for row in branch):
            state = "interactive"
        elif any(VISIBLE <= row["states"] for row in branch):
            state = "visible"
        else:
            state = "inactive"
        details.add(kind + "-" + state)
    return next(iter(details)) if len(details) == 1 else "ambiguous"


REVIEW_STEPS = (
    "first-window", "two-goals-created", "first-window-closed", "fresh-goals-verified",
    "native-pairing-verified", "fixture-ready", *FIREFOX_STEPS[:5],
    "review-dismissed-without-request", "firefox-closed", "fixture-retired",
    "pairing-removed", "inbox-still-empty",
)
REVIEW_EXIT = "firefox-review-exit"


class ReviewOnly(FirefoxSession):
    """Leave a verified review without asking for permission or activating delivery."""

    def unchanged_authority(self):
        require(not self.permission_request_started and not self.permission_click_started
                and not self.permission_click_completed and self.permission_prior is None
                and self.permission_return is None and not self.send_started
                and not self.handoff_started and not self.handoff_complete, REVIEW_EXIT)

    def mark(self, step):
        if step == "firefox-closed":
            self.unchanged_authority()
            require(self.closed and self.observations == list(REVIEW_STEPS[6:-4]), REVIEW_EXIT)
            self.observations.append(step)
            return
        require(step in FIREFOX_STEPS[:5], REVIEW_EXIT)
        super().mark(step)

    def check_departure(self, surface, original):
        from installed_firefox_popup import (
            before_native_permission, native, native_identity, permission_context, popup,
            disputed_permission_window, native_permission_fragments,
        )
        self.unchanged_authority()
        rows, frame, tree = surface
        require(self.fixture_selected(rows) and popup(rows)[0] is None
                and tree.selected == self.preopen_tree.selected, REVIEW_EXIT)
        context = permission_context(rows, self.process.pid)
        state, _ = self.current_permission(rows)
        baseline = before_native_permission(rows, state)
        require(context == self.permission_context and (context, baseline) == self.preopen_notification,
                REVIEW_EXIT)
        chrome = native(rows)
        require(not disputed_permission_window(chrome, context)
                and not any(native_permission_fragments(chrome)), REVIEW_EXIT)
        require(all(native_identity(row)[1:] != original[1:] for row in rows), REVIEW_EXIT)
        known = {identity for _, identity, visible in self.preopen_tree.nodes if visible}
        panels = {"panel", "internal frame", "menu", "popup menu", "dialog", "file chooser",
                  "alert", "document web", "notification"}
        require(all(identity in known for _, identity, visible in tree.nodes
                    if visible and identity[2] in panels), REVIEW_EXIT)
        require(not any(row["role"] in {"dialog", "file chooser", "popup menu", "alert"}
                        and row["states"] & {"ACTIVE", "FOCUSED", "SHOWING"} for row in chrome), REVIEW_EXIT)

    def leave_review(self, stamp):
        self.unchanged_authority()
        require(self.observations == list(FIREFOX_STEPS[:5]) and not self.close_started
                and not self.closed, REVIEW_EXIT)
        original = self.permission_snapshot(requesting=True)
        focused = self.focus_review_choice(original, stamp)
        self.unchanged_authority()
        # The same two complete observations that precede an ordinary permission
        # request have established focus. Escape is the only input at this point.
        self.close_started = True
        self.close_key("Escape")
        self.check_departure(self.closing_surface(verify_tabs=True), focused.popup[0])
        self.check_departure(self.closing_surface(bind_tabs=True), focused.popup[0])
        self.observations.append("review-dismissed-without-request")
        self.quit_verified_window()

    def review_only(self):
        self.navigate_fixture()
        self.capture_empty_notification_baseline()
        self.open_popup()
        self.wait(self.unread, "firefox-unread")
        self.mark("firefox-unread-preview")
        stamp = self.read()
        self.mark("firefox-listing-reviewed")
        self.leave_review(stamp)
        self.unchanged_authority()


def prove_review(desktop, stage, firefox, home, workspace, receipt):
    steps = receipt["observations"]
    with visit(desktop, receipt, "first") as window:
        create_goal(window, GOAL)
        create_goal(window, OTHER_GOAL)
        steps.append("two-goals-created")
    goals, _ = verify_closed(workspace)
    steps.append("fresh-goals-verified")
    with preserve_failure(paired(home, workspace, receipt["package"]["receiverSha256"]), receipt, "pairing"):
        steps.append("native-pairing-verified")
        with preserve_failure(fixture(stage), receipt, "fixture"):
            steps.append("fixture-ready")
            browser = ReviewOnly(firefox, stage / XPI)
            with preserve_failure(retire_browser(browser), receipt, "browser"):
                try:
                    browser.start()
                    browser.review_only()
                    require(browser.closed and browser.observations == list(REVIEW_STEPS[6:-3]), REVIEW_EXIT)
                finally:
                    steps.extend(browser.observations)
        steps.append("fixture-retired")
    steps.append("pairing-removed")
    verify_closed(workspace, goals)
    steps.append("inbox-still-empty")
