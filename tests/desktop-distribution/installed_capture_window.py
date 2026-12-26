"""Exercise the saved public posting's exact documents in two installed desktop visits."""

from __future__ import annotations

import os
from pathlib import Path
import re

from installed_capture_records import CONTRIBUTION, SOURCE, MOTIVATION
from installed_desktop_window import (
    BUTTONS, ENTRIES, VISIBLE_TEXT_ROLES, controls, in_view, require, text_values,
)
from installed_inbox_receipts import A, B, GOAL, OTHER_GOAL, Receipt, Receiver
from installed_inbox_window import (
    STAMP, agent_open, create_goal, deliver_and_link, earlier_goal, foreign_receipt_visible,
    later_goal_empty, reopen_saved_assessment, save_direct_assessment, select_for_agent,
    selected_reference,
)


PACKET_ACTION = "Prepare or reopen CV and letter"
DOCUMENT_MARKS = {"cv-contribution", "letter-motivation", "letter-contribution"}
SAVED_HEADING = "CV and letter · Version 1 · Latest saved"
PREPARE_STEPS = (
    "fact-confirmed", "goals-saved", "first-capture-linked", "second-capture-linked",
    "assessment-saved", "packet-opened", "packet-wording-approved", "packet-reviewed",
    "packet-saved", "packet-returned",
)
REOPEN_STEPS = (
    "other-goal-empty", "goal-reopened", "agent-listing-selected", "original-assessment-reopened",
    "original-packet-reopened", "word-export-confirmed", "packet-returned-to-agent",
)
REASONS = {
    "capture-fact", "capture-packet-open", "capture-packet-identity", "capture-packet-motivation",
    "capture-fact-control", "capture-fact-focus", "capture-fact-clipped", "capture-fact-already-selected",
    "capture-fact-key", "capture-fact-readback",
    "capture-packet-approval", "capture-packet-fact", "capture-packet-wording", "capture-packet-preview",
    "capture-packet-documents", "capture-packet-evidence", "capture-packet-save", "capture-packet-time",
    "capture-packet-history", "capture-packet-export", "capture-agent-selection", "capture-agent-return",
}


def direct_packet_action(receipt: Receipt):
    prefix = f"{PACKET_ACTION} for {receipt.title}, from your browser, Lever public posting · {receipt.posting_id} · "
    suffix = f" UTC · Reference {receipt.receipt_id}"
    return re.compile(re.escape(prefix) + r"[^·]+" + re.escape(suffix))


def document_marks(tree, viewport):
    """Associate exact reading observations with each named document in tree order."""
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


def saved_packet_times(tree, viewport):
    pattern = re.compile(rf"Saved ({STAMP}) · evidence reviewed {STAMP}")
    return {match for node in tree if node["role"] in VISIBLE_TEXT_ROLES and in_view(node, viewport)
            for value in text_values(node) for match in pattern.findall(value)}


def original_history(rows):
    versions = [node for node in rows if node["role"] in BUTTONS and "VISIBLE" in node["states"]
                and node["name"].startswith("Open saved version ")]
    return len(versions) == 1 and len(controls(rows, "Open saved version 1", BUTTONS)) == 1


def confirm_fact(window):
    reason = "capture-fact"
    window.click("Career profile", reason)
    window.observe("No confirmed facts yet.", reason=reason)
    window.click("Add a fact", reason)
    window.select_first("Type", "Project", reason)
    window.type("What did you do?", CONTRIBUTION, reason)
    window.type("Source reference", SOURCE, reason)
    window.click("Review fact", reason)
    window.expect("Confirm and save", reason=reason)
    window.observe("Review fact", "Project", CONTRIBUTION, SOURCE, "Not yet confirmed", reason=reason)
    window.click("Confirm and save", reason)
    window.expect("Add a fact", reason=reason)
    window.observe("Confirmed by you", "Project", CONTRIBUTION, SOURCE, reason=reason)
    window.click("Back to Today", reason)
    window.expect("Browser inbox", reason=reason)


def packet_identity(window, chosen: Receipt, other: Receipt, heading):
    reason = "capture-packet-identity"
    window.observe(heading, GOAL, chosen.title, "Browser", "Captured " + chosen.observed_at,
                   "Receipt " + chosen.receipt_id, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)
    window.disclose("Original listing", reason)
    window.observe(chosen.url, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)


def read_packet(window, chosen: Receipt, other: Receipt, heading):
    packet_identity(window, chosen, other, heading)
    seen = set()

    def collect(tree, viewport):
        require(not foreign_receipt_visible(tree, other), "capture-packet-identity")
        seen.update(document_marks(tree, viewport))

    window.scan(collect, lambda: DOCUMENT_MARKS <= seen, "capture-packet-documents")
    window.disclose("Evidence used in this version", "capture-packet-evidence")
    window.observe(CONTRIBUTION, SOURCE, reason="capture-packet-evidence")


def packet_time(window):
    reason = "capture-packet-time"
    found = set()

    def collect(tree, viewport):
        found.update(saved_packet_times(tree, viewport))
        require(len(found) <= 1, reason)

    window.scan(collect, lambda: len(found) == 1, reason)
    require(len(found) == 1, reason)
    return next(iter(found))


def prepare_packet(window, first: Receipt, second: Receipt, mark):
    direct = direct_packet_action(second)
    window.click(direct, "capture-packet-open")
    window.expect("Review CV and cover letter", reason="capture-packet-open")
    packet_identity(window, second, first, "Application packet")
    mark("packet-opened")

    window.type("Why are you applying?", MOTIVATION, "capture-packet-motivation")
    window.toggle("I approve this motivation for the letter", "capture-packet-approval")
    window.toggle("Include " + CONTRIBUTION, "capture-packet-fact")
    for label in ("CV wording", "Cover letter wording"):
        field = window.focus(label, ENTRIES, "capture-packet-wording")
        require(field["text"] == CONTRIBUTION, "capture-packet-wording")
    window.toggle("I confirm my revised wording matches this fact", "capture-packet-approval")
    mark("packet-wording-approved")

    window.click("Review CV and cover letter", "capture-packet-preview")
    window.expect("Save reviewed version", reason="capture-packet-preview")
    read_packet(window, second, first, "Review both documents")
    mark("packet-reviewed")
    window.click("Save reviewed version", "capture-packet-save")
    window.expect("Export Word documents", reason="capture-packet-save")
    read_packet(window, second, first, SAVED_HEADING)
    saved_at = packet_time(window)
    mark("packet-saved")

    window.click("Back to listing", "return-focus")
    window.return_focus(direct)
    mark("packet-returned")
    return saved_at


def expect_unselected_packet(window, first: Receipt, second: Receipt, reason):
    # Inspect the Agent view without activating a version or moving the later
    # return focus. A current, selected Browser vacancy remains separate from a
    # choice to adopt a reviewed packet for the session.
    expected = "Choose a reviewed version for " + second.title + "."

    def matches(rows):
        visible = {value for node in rows if "VISIBLE" in node["states"] for value in text_values(node)}
        return (selected_reference(rows, second, first) and any(expected in value for value in visible)
                and not any("Selected reviewed version " in value or "Selected in Agent · Version " in value
                            for value in visible))

    window.wait(matches, reason)


def export_confirmation(root=None):
    """Match the named CV and letter in the actual order without reporting local paths."""
    if root is None:
        root = Path(os.environ["XDG_DATA_HOME"]) / "com.ejupilabs.kareero"
    reason = "capture-packet-export"
    parent = root / "application-exports"
    require(parent.is_dir() and not parent.is_symlink(), reason)
    sessions = list(parent.iterdir())
    require(len(sessions) == 1 and not sessions[0].is_symlink()
            and re.fullmatch(r"packet-[A-Za-z0-9_-]+", sessions[0].name), reason)
    version = sessions[0] / "Version 1"
    cv, letter = version / "CV.docx", version / "Cover letter.docx"
    require(not version.is_symlink() and all(path.is_file() and not path.is_symlink()
                                             for path in (cv, letter)), reason)
    return f"Files saved on this device. CV: {cv} · Cover letter: {letter}"


def reopen_packet(window, first: Receipt, second: Receipt, expected_time, mark):
    reason = "capture-packet-history"
    expect_unselected_packet(window, first, second, "capture-agent-selection")
    window.click(PACKET_ACTION, reason)
    window.wait(original_history, reason)
    packet_identity(window, second, first, "Application packet")
    window.observe("Saved versions", "Latest · " + expected_time, reason=reason)
    require(original_history(window.snapshot()), reason)
    window.click("Open saved version 1", reason)
    window.expect("Export Word documents", reason=reason)
    read_packet(window, second, first, SAVED_HEADING)
    saved_at = packet_time(window)
    require(saved_at == expected_time, "capture-packet-time")
    mark("original-packet-reopened")

    reason = "capture-packet-export"
    window.click("Export Word documents", reason)
    window.observe("Files saved on this device.", reason=reason)
    window.observe(export_confirmation(), reason=reason)
    mark("word-export-confirmed")
    window.click("Back to agent session", "return-focus")
    window.return_focus(PACKET_ACTION)
    expect_unselected_packet(window, first, second, "capture-agent-return")
    mark("packet-returned-to-agent")
    return saved_at


def prepare(window, receiver: Receiver, mark) -> tuple[Receipt, Receipt, str, str]:
    confirm_fact(window)
    mark("fact-confirmed")
    create_goal(window, GOAL)
    create_goal(window, OTHER_GOAL)
    mark("goals-saved")
    first = deliver_and_link(window, receiver, A)
    mark("first-capture-linked")
    second = deliver_and_link(window, receiver, B, first)
    mark("second-capture-linked")
    earlier_goal(window)
    assessment = save_direct_assessment(window, first, second)
    mark("assessment-saved")
    packet = prepare_packet(window, first, second, mark)
    return first, second, assessment, packet


def reopen(window, first: Receipt, second: Receipt, assessment_saved_at, packet_saved_at, mark) -> tuple[str, str]:
    later_goal_empty(window)
    mark("other-goal-empty")
    earlier_goal(window)
    mark("goal-reopened")
    agent_open(window)
    select_for_agent(window, first, second)
    expect_unselected_packet(window, first, second, "capture-agent-selection")
    mark("agent-listing-selected")
    assessment = reopen_saved_assessment(window, first, second, assessment_saved_at)
    require(assessment == assessment_saved_at, "agent-assessment-history")
    mark("original-assessment-reopened")
    packet = reopen_packet(window, first, second, packet_saved_at, mark)
    return assessment, packet
