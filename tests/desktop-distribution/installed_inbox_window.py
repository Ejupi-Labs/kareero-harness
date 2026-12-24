"""Exercise the installed browser inbox and exact Agent assessment with physical input."""

from __future__ import annotations

import re

from installed_desktop_window import (
    BUTTONS, DISCLOSURES, SELECTS, controls, in_view, normalize, require, text_values, visible_text,
)
from installed_inbox_receipts import A, B, CRITERION, GOAL, OTHER_GOAL, TITLE, Receipt, Receiver


SEARCH = "Technicienne"
STAMP = r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,9})?(?:Z|\+00:00)"
LINKED = "Linked to " + GOAL + " on this device."
UNCERTAIN = "Kareero could not confirm whether this listing was linked to " + GOAL + "."
GROUP = "From your browser, 2 linked"
EMPTY_GROUP = "From your browser, No browser listings linked to this goal."
EVIDENCE_ROLES = {"paragraph", "label", "heading", "text", "static", "status bar", "alert",
                  "description term", "description value", "section-text", "combo box",
                  "menu item", "list item", "push button", "button"}


def direct_action(receipt: Receipt):
    prefix = f"Assess for this goal for {receipt.title}, from your browser, Lever public posting · {receipt.posting_id} · "
    suffix = f" UTC · Reference {receipt.receipt_id}"
    return re.compile(re.escape(prefix) + r"[^·]+" + re.escape(suffix))


def agent_inspect(receipt: Receipt):
    return f"View browser listing for {receipt.title}, from your browser, listing {receipt.receipt_id}"


def agent_use(receipt: Receipt):
    return f"Use {receipt.title}, From your browser, reference {receipt.receipt_id}"


def identity_values(receipt: Receipt):
    return receipt.posting_id, receipt.url, receipt.receipt_id, receipt.operation_id, receipt.digest


def foreign_receipt_visible(rows, receipt: Receipt):
    return any(value in text for row in rows if row["role"] in EVIDENCE_ROLES and "VISIBLE" in row["states"]
               for text in (*text_values(row), row.get("description", "")) for value in identity_values(receipt))


def describes_reference(node, chosen: Receipt, other: Receipt):
    description = normalize(node.get("description", ""))
    reference = re.escape("Reference " + chosen.receipt_id)
    return (chosen.title in description and "From your browser" in description
            and re.search(r"(?<![a-zA-Z0-9])" + reference + r"(?![a-zA-Z0-9-])", description) is not None
            and not any(value in description for value in identity_values(other)))


def selected_reference(rows, chosen: Receipt, other: Receipt):
    for name in ("Check saved assessment", "Open listing assessment"):
        actions = controls(rows, name, BUTTONS)
        if len(actions) != 1 or not describes_reference(actions[0], chosen, other):
            return False
    return True


def link_description(node):
    marker = re.escape("Destination · " + GOAL)
    return re.fullmatch(marker + r"(?: " + marker + r")*", normalize(node.get("description", ""))) is not None


def destination_matches(rows):
    selectors = controls(rows, "Saved goal", SELECTS)
    actions = controls(rows, "Link to selected goal", BUTTONS)
    if len(selectors) != 1 or len(actions) != 1:
        return False
    selected = selectors[0].get("selected", ())
    return (not selected or set(selected) == {GOAL}) and link_description(actions[0])


def named_result(label, result):
    return re.compile(re.escape(label) + r"(?: " + re.escape(result) + r")?")


def confirmed_link(rows):
    return bool(controls(rows, named_result("Back", LINKED), BUTTONS)) and any(
        LINKED in text for row in rows if "VISIBLE" in row["states"] for text in text_values(row))


def create_goal(window, title):
    reason = "goal-save"
    window.click("Create a goal", reason)
    window.type("Goal title", title, reason)
    window.click("Save goal", reason)
    window.expect("Open goal", reason=reason)
    window.observe(title, "Goal saved on this device", reason=reason)
    window.click("Back to Today", reason)
    window.expect("Browser inbox", reason=reason)


def earlier_goal(window):
    reason = "goal-earlier"
    rows = window.wait(lambda tree: controls(tree, "Find an earlier goal", BUTTONS)
                       or controls(tree, "Hide earlier goals", BUTTONS), reason)
    if controls(rows, "Find an earlier goal", BUTTONS):
        window.click("Find an earlier goal", reason)
    earlier = re.compile(re.escape("Open " + GOAL + ", ") + r".+ UTC")
    window.click(earlier, reason)
    window.expect("Open agent session", reason=reason)
    window.observe(GOAL, "Saved on this device", reason=reason)


def later_goal_empty(window):
    reason = "goal-other-empty"
    later = re.compile(re.escape("Open goal, " + OTHER_GOAL + ", ") + r"(?:Most recent goal|Last confirmed in this session)")
    window.click(later, reason)
    window.observe(OTHER_GOAL, "Saved on this device", reason=reason)
    window.focus(EMPTY_GROUP, DISCLOSURES, reason)
    window.click("Back to Today", reason)
    window.expect("Browser inbox", reason=reason)


def linked_focus(window, name, reason, *, context=None):
    """Observe an unchanged native focus arrival without navigating to it."""
    def ready(rows):
        candidates = [row for row in rows if row["role"] in BUTTONS and "VISIBLE" in row["states"]
                      and (row["name"] == name if isinstance(name, str) else name.fullmatch(row["name"]))]
        focused = [row for row in rows if "FOCUSED" in row["states"]
                   and ("FOCUSABLE" in row["states"] or row["role"] in BUTTONS)
                   and row["role"] not in ("scroll pane", "document web")]
        return (len(candidates) == len(focused) == 1 and focused[0] is candidates[0]
                and controls(rows, name, BUTTONS) == candidates and in_view(candidates[0], window.client())
                and (context is None or context(rows)))

    window.wait(ready, reason, seconds=2)


def deliver_and_link(window, receiver: Receiver, posting, other: Receipt | None = None, *,
                     choose_earlier=False, stop_at_confirmation=False):
    receipt = receiver.admit(posting)
    receiver.check(receipt, "MATCHING_CURRENT")
    reason = "inbox-review"
    window.click("Browser inbox", reason)
    window.expect("Choose a goal", reason=reason)
    window.observe(receipt.title, receipt.url, receipt.posting_id, receipt.observed_at,
                   "Lever public posting", "Employer", "Not captured", "The job description was not captured.",
                   "This listing is waiting for a goal.", reason=reason)
    if other is not None:
        require(not foreign_receipt_visible(window.snapshot(), other), reason)

    reason = "inbox-link"
    window.click("Choose a goal", reason)
    window.observe("Choose the goal this listing belongs to. 2 goals shown.", reason=reason)
    picker = window.focus("Saved goal", SELECTS, reason)
    if choose_earlier or GOAL not in picker.get("selected", ()):
        # The two distinct titles are displayed newest first. The deliberate
        # End choice must still be confirmed as the earlier goal before Link.
        window.key("End", reason)
    window.wait(destination_matches, reason)
    link = window.focus("Link to selected goal", BUTTONS, reason)
    require(link_description(link) and destination_matches(window.snapshot()), reason)
    window.key("Return", reason)
    check = "Check assignment " + UNCERTAIN if choose_earlier else named_result("Check assignment", UNCERTAIN)
    rows = window.wait(lambda tree: confirmed_link(tree) or controls(tree, check, BUTTONS), reason)
    if choose_earlier and confirmed_link(rows):
        require(not controls(rows, check, BUTTONS), reason)
    if not confirmed_link(rows):
        # Resolve the original uncertain link once. An unresolved check or a
        # proposed Retry is a held verification, with no second assignment.
        window.click(check, reason)
        window.wait(confirmed_link, reason)
    receiver.check(receipt, "EMPTY")
    if not stop_at_confirmation:
        window.click(named_result("Back", LINKED), reason)
        window.return_focus("Browser inbox")
    return receipt


def listing_evidence(window, chosen: Receipt, other: Receipt, reason):
    window.observe(chosen.title, chosen.url, chosen.posting_id, chosen.observed_at,
                   "Lever public posting", "Employer", "Not captured", "The job description was not captured.",
                   GOAL, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)


def assessment_evidence(window, chosen: Receipt, other: Receipt, reason, heading):
    window.observe(heading, "Goal", GOAL, "Vacancy", chosen.title, "Original listing", chosen.url,
                   "Read in the browser", chosen.observed_at, "lever-posting", "Captured excerpt",
                   "No excerpt was available when this listing was read.", reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)
    window.disclose("Local capture receipt", reason)
    window.observe("https://jobs.lever.co", "Listing ID", chosen.posting_id, "Receipt", chosen.receipt_id,
                   "Send operation", chosen.operation_id, "Observation digest", chosen.digest, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)


def unknown_finding(window, reason):
    window.observe("Placement type · Unknown", "No confirmed evidence", "There is no comparable confirmed evidence.",
                   reason=reason)
    verified = set()
    expression = re.compile(r"Your criterion.{0,80}\b" + re.escape(CRITERION) +
                            r"\b.{0,80}Observed.{0,80}\bUnknown\b")

    def collect(rows, viewport):
        if expression.search(visible_text(rows, viewport)):
            verified.add("placement")

    window.scan(collect, lambda: bool(verified), reason)


def assessment_time(window, reason):
    times = set()
    expression = re.compile(r"Saved on this device (" + STAMP + r")")

    def collect(rows, viewport):
        times.update(expression.findall(visible_text(rows, viewport)))

    window.scan(collect, lambda: len(times) == 1, reason)
    require(len(times) == 1, reason)
    return next(iter(times))


def save_direct_assessment(window, first: Receipt, second: Receipt):
    reason = "assessment-direct-review"
    window.disclose(GROUP, reason)
    selected = direct_action(second)
    window.click(selected, reason)
    window.expect("Review findings", reason=reason)
    assessment_evidence(window, second, first, reason, "Assess for this goal")
    window.observe("No assessments saved for this vacancy.", reason=reason)
    window.toggle("Placement type", reason)
    window.select_first("Desired placement", "Internship", reason)
    window.select_first("Placement evidence", "No confirmed evidence", reason)
    window.click("Review findings", reason)
    window.expect("Save assessment", reason=reason)
    assessment_evidence(window, second, first, reason, "Review findings")
    unknown_finding(window, reason)

    reason = "assessment-direct-save"
    window.click("Save assessment", reason)
    window.expect("Assess again", reason=reason)
    assessment_evidence(window, second, first, reason, "Assessment saved")
    unknown_finding(window, reason)
    when = assessment_time(window, reason)
    window.click("Back to vacancy", "return-focus")
    window.return_focus(selected)

    reason = "assessment-other-empty"
    other = direct_action(first)
    window.click(other, reason)
    window.expect("Review findings", reason=reason)
    assessment_evidence(window, first, second, reason, "Assess for this goal")
    window.observe("No assessments saved for this vacancy.", reason=reason)
    require(not controls(window.snapshot(), re.compile(r"Open assessment from .+"), BUTTONS), reason)
    window.click("Back to vacancy", "return-focus")
    window.return_focus(other)
    return when


def agent_open(window):
    reason = "agent-open"
    window.click("Open agent session", reason)
    window.expect("Search saved vacancies", reason=reason)
    window.observe("Agent session", GOAL, reason=reason)


def select_for_agent(window, first: Receipt, second: Receipt):
    reason = "agent-saved-search"
    window.type("Search terms for saved vacancies", SEARCH, reason)
    window.click("Search saved vacancies", reason)
    inspect = agent_inspect(second)
    window.expect(agent_inspect(first), reason=reason)
    window.expect(inspect, reason=reason)
    window.observe("2 saved vacancies matched.", TITLE, reason=reason)

    reason = "agent-listing-inspect"
    window.click(inspect, reason)
    window.expect("Back to saved results", reason=reason)
    window.observe("Saved listing loaded.", reason=reason)
    listing_evidence(window, second, first, reason)
    window.click("Back to saved results", "return-focus")
    window.return_focus(inspect)
    window.click(agent_use(second), "agent-selection")


def confirm_agent_reference(window, first: Receipt, second: Receipt, reason):
    window.wait(lambda rows: selected_reference(rows, second, first), reason)
    window.observe("Assessment for the selected vacancy", TITLE, "Reference " + second.receipt_id, reason=reason)
    for name in ("Check saved assessment", "Open listing assessment"):
        node = window.focus(name, BUTTONS, reason)
        require(describes_reference(node, second, first), reason)
        require("Reference " + second.receipt_id in visible_text(window.snapshot(), window.client()), reason)
    require(selected_reference(window.snapshot(), second, first), reason)


def reopen_saved_assessment(window, first: Receipt, second: Receipt, expected_time=None):
    reason = "agent-reference"
    confirm_agent_reference(window, first, second, reason)
    window.click("Open listing assessment", reason)
    reason = "agent-assessment-history"
    history = re.compile(r"Open assessment from (" + STAMP + r")")
    row = window.expect(history, reason=reason)
    when = history.fullmatch(row["name"]).group(1)
    require(expected_time is None or when == expected_time, reason)
    require(len(controls(window.snapshot(), history, BUTTONS)) == 1, reason)
    window.click(row["name"], reason)
    window.expect("Back to assessments", reason=reason)
    assessment_evidence(window, second, first, reason, "Saved assessment")
    unknown_finding(window, reason)
    require(assessment_time(window, reason) == when, reason)
    window.click("Back to agent session", "return-focus")
    window.return_focus("Open listing assessment")
    confirm_agent_reference(window, first, second, "agent-reference-return")
    return when


def prepare(window, receiver: Receiver) -> tuple[Receipt, Receipt, str]:
    create_goal(window, GOAL)
    create_goal(window, OTHER_GOAL)
    first = deliver_and_link(window, receiver, A)
    second = deliver_and_link(window, receiver, B, first)
    earlier_goal(window)
    when = save_direct_assessment(window, first, second)
    agent_open(window)
    select_for_agent(window, first, second)
    reopen_saved_assessment(window, first, second, when)
    return first, second, when


def reopen(window, first: Receipt, second: Receipt) -> str:
    later_goal_empty(window)
    earlier_goal(window)
    agent_open(window)
    # The retained session must already identify the chosen browser receipt.
    # Do not search, select another result or submit an assessment on this visit.
    return reopen_saved_assessment(window, first, second)
