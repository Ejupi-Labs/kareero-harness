"""Exercise the saved public posting's exact documents in separate installed desktop visits."""

from __future__ import annotations

import os
from pathlib import Path
from installed_form_reader import (folder_receipt_read, form_observation, rectangle_contains,
                                   reviewed_word_session, tree_index)
from installed_first_fact import (empty_application, first_fact as exercise_first_fact, observe_document_pair,
                                  require_return_evidence)
from installed_packet_question import CONTRIBUTION_DETAILS, owns_keyboard
import re
import time

from installed_capture_records import CONTRIBUTION, SOURCE, MOTIVATION, LATER_SEARCH, CapturePacketSnapshot
from installed_desktop_window import (
    BUTTONS, DISCLOSURES, ENTRIES, SELECTS, VISIBLE_TEXT_ROLES, controls, in_view, require, text_values,
)
from installed_inbox_receipts import A, B, GOAL, OTHER_GOAL, Receipt, Receiver
from installed_inbox_window import (
    GROUP, LINKED, SEARCH, STAMP, agent_inspect, agent_open, create_goal, deliver_and_link, earlier_goal, foreign_receipt_visible,
    later_goal_empty, linked_focus, reopen_saved_assessment, save_direct_assessment, select_for_agent,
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
    "capture-packet-motivation-question", "capture-packet-motivation-control", "capture-packet-motivation-clipped",
    "capture-packet-motivation-role", "capture-packet-motivation-relation",
    "capture-packet-motivation-duplicate", "capture-packet-motivation-name", "capture-packet-motivation-state",
    "capture-packet-motivation-focus", "capture-packet-motivation-entry", "capture-packet-motivation-readback",
    "capture-fact-control", "capture-fact-focus", "capture-fact-clipped", "capture-fact-already-selected",
    "capture-fact-key", "capture-fact-readback",
    "capture-packet-approval", "capture-packet-fact", "capture-packet-wording", "capture-packet-preview",
    "capture-packet-documents", "capture-packet-evidence", "capture-packet-save", "capture-packet-time",
    "capture-packet-history", "capture-packet-export", "capture-agent-selection", "capture-agent-return",
}
REASONS.update({"capture-packet-form-reader-unavailable", "capture-packet-form-reader-retirement"})
REASONS.update("capture-fact-" + detail for detail in CONTRIBUTION_DETAILS)
REASONS.update(prefix + "-" + detail
    for prefix in ('capture-fact', 'capture-packet-motivation', 'capture-packet-approval', 'capture-packet-wording')
    for detail in ("control", "name", "relation", "role", "state", "duplicate", "focus", "clipped",
                   "already-selected", "key", "entry", "readback"))



ATTACHMENT_STEPS = (
    "attachment-goal-reopened", "attachment-listing-still-selected", "attachment-original-packet-reopened",
    "attachment-word-pair-matched", "attachment-session-choice-offered", "attachment-session-pair-confirmed",
    "attachment-no-account",
)
ATTACHMENT_REASONS = {
    "attachment-input", "attachment-history", "attachment-identity", "attachment-word-pair", "attachment-file-size",
    "attachment-digest-control", "attachment-file-digest", "attachment-session-offer",
    "attachment-session-confirmation", "attachment-session-files", "attachment-no-account",
}
HANDBACK_STEPS = (
    "attachment-handback-focus", "attachment-handback-version", "attachment-handback-pair-matched",
    "attachment-handback-returned",
)
ATTACHMENT_NAMES = ("CV.docx", "Cover letter.docx")
ATTACHMENT_SESSION = "Continue with reviewed Word attachments"
ACCOUNT_GUIDANCE = "Open Connections to connect a Gmail account before reviewing this application."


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


def packet_identity(window, chosen: Receipt, other: Receipt, heading, *, reason="capture-packet-identity"):
    window.observe(heading, GOAL, chosen.title, "Browser", "Captured " + chosen.observed_at,
                   "Receipt " + chosen.receipt_id, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)
    window.disclose("Original listing", reason)
    window.observe(chosen.url, reason=reason)
    require(not foreign_receipt_visible(window.snapshot(), other), reason)


def read_packet(window, chosen: Receipt, other: Receipt, heading, *, first_fact=False):
    packet_identity(window, chosen, other, heading)
    seen = set()

    def collect(tree, viewport):
        require(not foreign_receipt_visible(tree, other), "capture-packet-identity")
        seen.update(document_marks(tree, viewport))

    window.scan(collect, lambda: DOCUMENT_MARKS <= seen, "capture-packet-documents")
    if first_fact:
        observe_document_pair(window, chosen.title, CONTRIBUTION, MOTIVATION, require)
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


def prepare_packet(window, first: Receipt, second: Receipt, mark, *, first_fact=False):
    action = PACKET_ACTION if first_fact else direct_packet_action(second)
    if first_fact:
        expect_unselected_packet(window, first, second, "capture-agent-selection")
    window.click(action, "capture-packet-open")
    window.expect("Review CV and cover letter", reason="capture-packet-open")
    packet_identity(window, second, first, "Application packet")
    mark("packet-opened")

    if first_fact:
        def returned_identity(rows, packet):
            reason = "capture-packet-identity"
            require_return_evidence(packet, (GOAL + " · Browser", second.title, "Captured " + second.observed_at,
                                             "Receipt " + second.receipt_id, second.url), require, reason)
            require(not foreign_receipt_visible(rows, first), reason)

        exercise_first_fact(window, lambda: packet_identity(window, second, first, "Application packet"),
                            returned_identity, GOAL, second.title, CONTRIBUTION, SOURCE, MOTIVATION, mark, require)
        with form_observation(window):
            window.toggle("I confirm my revised wording matches this fact", "capture-packet-approval")
    else:
        with form_observation(window):
            window.observe("Why are you applying?", reason="capture-packet-motivation-question")
            window.toggle("Include " + CONTRIBUTION, "capture-packet-fact")
            window.type("Why are you applying?", MOTIVATION, "capture-packet-motivation")
            window.toggle("I approve this motivation for the letter", "capture-packet-approval")
            for label in ("CV wording", "Cover letter wording"):
                field = window.focus(label, ENTRIES, "capture-packet-wording")
                require(field["text"] == CONTRIBUTION, "capture-packet-wording")
            window.toggle("I confirm my revised wording matches this fact", "capture-packet-approval")
    mark("packet-wording-approved")

    window.click("Review CV and cover letter", "capture-packet-preview")
    window.expect("Save reviewed version", reason="capture-packet-preview")
    read_packet(window, second, first, "Review both documents", first_fact=first_fact)
    mark("packet-reviewed")
    window.click("Save reviewed version", "capture-packet-save")
    window.expect("Export Word documents", reason="capture-packet-save")
    read_packet(window, second, first, SAVED_HEADING, first_fact=first_fact)
    saved_at = packet_time(window)
    mark("packet-saved")

    window.click("Back to agent session" if first_fact else "Back to listing", "return-focus")
    window.return_focus(action)
    if first_fact:
        expect_unselected_packet(window, first, second, "capture-agent-return")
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


def reopen_packet(window, first: Receipt, second: Receipt, expected_time, mark, *, first_fact=False, direct=False, export=True):
    reason = "capture-packet-history"
    action = direct_packet_action(second) if direct else PACKET_ACTION
    if direct:
        window.disclose(GROUP, reason)
    else:
        expect_unselected_packet(window, first, second, "capture-agent-selection")
    window.click(action, reason)
    window.wait(original_history, reason)
    packet_identity(window, second, first, "Application packet")
    window.observe("Saved versions", "Latest · " + expected_time, reason=reason)
    require(original_history(window.snapshot()), reason)
    window.click("Open saved version 1", reason)
    window.expect("Export Word documents", reason=reason)
    read_packet(window, second, first, SAVED_HEADING, first_fact=first_fact)
    saved_at = packet_time(window)
    require(saved_at == expected_time, "capture-packet-time")
    mark("direct-original-packet-reopened" if direct else "original-packet-reopened")

    if export:
        reason = "capture-packet-export"
        window.click("Export Word documents", reason)
        window.observe("Files saved on this device.", reason=reason)
        window.observe(export_confirmation(), reason=reason)
        mark("word-export-confirmed")
    window.click("Back to listing" if direct else "Back to agent session", "return-focus")
    window.return_focus(action)
    if direct:
        mark("direct-packet-returned")
    else:
        expect_unselected_packet(window, first, second, "capture-agent-return")
        mark("packet-returned-to-agent")
    return saved_at


def linked_editor_ready(rows, other: Receipt):
    headings = [index for index, row in enumerate(rows) if row["role"] == "heading"
                and "Application packet" in text_values(row) and "VISIBLE" in row["states"]]
    if len(headings) != 1 or foreign_receipt_visible(rows, other):
        return False
    editor = rows[headings[0]:]
    return (any(GOAL + " · Browser" in text_values(row) for row in editor if "VISIBLE" in row["states"])
            and len(controls(editor, "Back to listing", BUTTONS)) == 1
            and len(controls(editor, "Add a career fact", BUTTONS)) == 1)


def read_linked_application(window, first: Receipt, second: Receipt, mark):
    reason = "linked-prepare-focus"
    linked_focus(window, "Back " + LINKED, reason)
    window.key("Shift+Tab", reason)
    linked_focus(window, PACKET_ACTION, reason)
    mark("linked-prepare-focused")

    reason = "linked-original-editor"
    window.key("Return", reason)
    window.wait(lambda rows: linked_editor_ready(rows, first), reason)
    packet_identity(window, second, first, "Application packet", reason=reason)
    empty_application(window, require, check_answers=True, reason=reason)
    require(linked_editor_ready(window.snapshot(), first), reason)
    mark("linked-original-editor-opened")

    reason = "linked-listing-return"
    window.click("Back to listing", reason)
    linked_focus(window, direct_packet_action(second), reason)
    mark("linked-listing-returned")


def prepare(window, receiver: Receiver, mark, *, first_fact=False, saved_search=False) -> tuple[Receipt, Receipt, str, str]:
    first_fact = first_fact or saved_search
    if not first_fact:
        confirm_fact(window)
        mark("fact-confirmed")
    create_goal(window, GOAL)
    create_goal(window, OTHER_GOAL)
    mark("goals-saved")
    if saved_search:
        first = deliver_and_link(window, receiver, A, choose_earlier=True)
    else:
        first = deliver_and_link(window, receiver, A)
    mark("first-capture-linked")
    if saved_search:
        second = deliver_and_link(window, receiver, B, first, choose_earlier=True, stop_at_confirmation=True)
    else:
        second = deliver_and_link(window, receiver, B, first)
    mark("second-capture-linked")
    if saved_search:
        read_linked_application(window, first, second, mark)
    else:
        earlier_goal(window)
    assessment = save_direct_assessment(window, first, second)
    mark("assessment-saved")
    if first_fact:
        agent_open(window)
        select_for_agent(window, first, second)
        expect_unselected_packet(window, first, second, "capture-agent-selection")
        mark("agent-listing-selected")
    packet = prepare_packet(window, first, second, mark, **({"first_fact": True} if first_fact else {}))
    return first, second, assessment, packet


def reopen(window, first: Receipt, second: Receipt, assessment_saved_at, packet_saved_at, mark, *, first_fact=False) -> tuple[str, str]:
    later_goal_empty(window)
    mark("other-goal-empty")
    earlier_goal(window)
    mark("goal-reopened")
    if first_fact:
        reopen_packet(window, first, second, packet_saved_at, mark, first_fact=True, direct=True)
    agent_open(window)
    if not first_fact:
        select_for_agent(window, first, second)
    expect_unselected_packet(window, first, second, "capture-agent-selection")
    mark("agent-listing-retained" if first_fact else "agent-listing-selected")
    assessment = reopen_saved_assessment(window, first, second, assessment_saved_at)
    require(assessment == assessment_saved_at, "agent-assessment-history")
    mark("original-assessment-reopened")
    options = {"first_fact": True, "export": False} if first_fact else {}
    packet = reopen_packet(window, first, second, packet_saved_at, mark, **options)
    return assessment, packet


def validate_attachment_input(second, original, expected_files):
    require(isinstance(original, CapturePacketSnapshot) and original.selected_vacancy == second.vacancy_id
            and original.packet_version == 1 and isinstance(expected_files, tuple) and len(expected_files) == 2,
            "attachment-input")
    for name, file in zip(ATTACHMENT_NAMES, expected_files):
        require(isinstance(file, tuple) and len(file) == 3 and file[0] == name
                and type(file[1]) is int and file[1] > 0 and isinstance(file[2], str)
                and re.fullmatch(r"[a-f0-9]{64}", file[2]) is not None, "attachment-input")


def byte_label(size):
    # The installed UI formats the integer using the webview locale. Accept
    # ungrouped digits or correctly grouped digits, not a rounded size.
    forms = {str(size), f"{size:,}", f"{size:,}".replace(",", " ")}
    return r"(?:" + "|".join(re.escape(form) for form in sorted(forms)) + r") bytes"


def row_text(node):
    return (node["name"] or node["text"]).removeprefix("\ufffc")


def attachment_sections(rows, reason="attachment-word-pair"):
    """Use the named document headings to keep repeated SHA-256 controls separate."""
    headings = [(index, row_text(node)) for index, node in enumerate(rows)
                if node["role"] == "heading" and "VISIBLE" in node["states"]
                and row_text(node).endswith(".docx")]
    require(tuple(name for _, name in headings) == ATTACHMENT_NAMES, reason)
    first, second = (index for index, _ in headings)
    # The local-copy explanation belongs to the actions. Keep every paragraph
    # before that exact last explanation in the comparison, even a duplicate.
    actions = [index for index, row in enumerate(rows)
               if row["role"] in BUTTONS and row_text(row) == REVIEWED_SAVE and "VISIBLE" in row["states"]]
    require(len(actions) == 1 and actions[0] > second, reason)
    end = next((index for index in range(actions[0] - 1, second, -1)
                if rows[index]["role"] in ("paragraph", "heading", *BUTTONS)
                and "VISIBLE" in rows[index]["states"] and row_text(rows[index])), None)
    require(end is not None and rows[end]["role"] == "paragraph"
            and row_text(rows[end]) == "Saving creates a new local copy in Kareero’s application data. Nothing is sent.",
            reason)
    return rows[first:second], rows[second:end]


def summary_control(rows, name, reason):
    pattern = re.compile(re.escape(name)) if isinstance(name, str) else name
    candidates = [node for node in rows if node["role"] in DISCLOSURES + ("unknown",)
                  and {"VISIBLE", "ENABLED", "SENSITIVE"} <= node["states"]
                  and {"FOCUSABLE", "FOCUSED"} & node["states"] and pattern.fullmatch(row_text(node))]
    require(len(candidates) == 1, reason)
    return candidates[0]


def attachment_digest_control(rows, filename):
    require(filename in ATTACHMENT_NAMES, "attachment-digest-control")
    return summary_control(attachment_sections(rows)[ATTACHMENT_NAMES.index(filename)],
                           "SHA-256", "attachment-digest-control")


def focus_summary(window, locate, reason):
    # WebKit can expose native summaries as unnamed unknown roles and two
    # summaries may share the same label. The locator includes their specific
    # document scope; only the one reached by physical Tab may be activated.
    deadline = time.monotonic() + 28
    for _ in range(90):
        require(time.monotonic() < deadline, reason)
        node = locate(window.snapshot())
        if "FOCUSED" in node["states"]:
            def ready(rows):
                current = locate(rows)
                return "FOCUSED" in current["states"] and in_view(current, window.client())

            return locate(window.wait(ready, reason, seconds=2))
        window.key("Tab", reason)
        time.sleep(0.06)
    require(False, reason)


def attachment_observations(tree, viewport, original, expected_files, *, reason=None):
    """Require both ordered complete documents and record only fully visible evidence."""
    marks = set()
    for section, (name, size, digest), paragraphs in zip(attachment_sections(tree, reason or "attachment-word-pair"), expected_files,
                                                         (original.cv, original.letter)):
        semantic = [(node, row_text(node)) for node in section[1:]
                    if node["role"] in ("heading", "paragraph") and "VISIBLE" in node["states"] and row_text(node)]
        require(len(semantic) == len(paragraphs) + 2, reason or "attachment-word-pair")
        (size_node, size_text), (digest_node, digest_text) = semantic[:2]
        require(re.fullmatch(byte_label(size), size_text) is not None, reason or "attachment-file-size")
        require(digest_text == digest, reason or "attachment-file-digest")
        for node, label in ((section[0], "name"), (size_node, "size"), (digest_node, "digest")):
            if in_view(node, viewport):
                marks.add((name, label))
        for index, ((node, actual), (style, expected)) in enumerate(zip(semantic[2:], paragraphs)):
            require(node["role"] == ("paragraph" if style == "body" else "heading") and actual == expected,
                    reason or "attachment-word-pair")
            if in_view(node, viewport):
                marks.add((name, index))
    return marks


def open_saved_attachment_version(window, first, second, original):
    reason = "attachment-history"
    window.click(PACKET_ACTION, reason)
    window.wait(original_history, reason)
    packet_identity(window, second, first, "Application packet")
    window.observe("Saved versions", "Latest · " + original.packet_time, reason=reason)
    require(original_history(window.snapshot()), reason)
    window.click("Open saved version 1", reason)
    window.expect("Review Word attachments", reason=reason)
    packet_identity(window, second, first, SAVED_HEADING)
    require(packet_time(window) == original.packet_time, reason)


def read_attachment_pair(window, original, expected_files):
    for filename, _, digest in expected_files:
        def locate(rows):
            return attachment_digest_control(rows, filename)

        reason = "attachment-digest-control"
        node = focus_summary(window, locate, reason)
        if "EXPANDED" not in node["states"]:
            window.key("Return", reason)
        section = ATTACHMENT_NAMES.index(filename)
        window.wait(lambda rows: any(digest in text_values(item) and "VISIBLE" in item["states"]
                    for item in attachment_sections(rows)[section]), "attachment-file-digest")

    expected = {(name, label) for name, paragraphs in zip(ATTACHMENT_NAMES, (original.cv, original.letter))
                for label in ("name", "size", "digest", *range(len(paragraphs)))}
    seen = set()

    def collect(tree, viewport):
        seen.update(attachment_observations(tree, viewport, original, expected_files))

    window.scan(collect, lambda: seen == expected, "attachment-word-pair")


def session_attachment_rows(rows):
    headings = [(index, row_text(node)) for index, node in enumerate(rows)
                if node["role"] == "heading" and "VISIBLE" in node["states"]]
    starts = [index for index, name in headings if name == ATTACHMENT_SESSION]
    require(len(starts) == 1, "attachment-session-files")
    end = next((index for index, name in headings if index > starts[0] and name == "Opportunities"), None)
    require(end is not None, "attachment-session-files")
    return rows[starts[0]:end]


def current_selection(second, version=None):
    value = f"Current selection · {second.title} · Unknown employer · {second.vacancy_id}"
    return value if version is None else value + f" · Reviewed version {version}"


def selected_session_row(rows, expected):
    return any(expected in text_values(node) for node in session_attachment_rows(rows) if "VISIBLE" in node["states"])


def read_session_offer(window, second, original):
    reason = "attachment-session-offer"
    window.expect("Use these reviewed documents", reason=reason)
    window.observe(ATTACHMENT_SESSION, GOAL, "Choose these reviewed documents before composing mail.",
                   current_selection(second), reason=reason)
    require(selected_session_row(window.snapshot(), current_selection(second)), reason)
    require(no_mail_form(window.snapshot()), reason)


def session_receipt_pair(rows, label, value):
    # Read a label and its adjacent value within the attachment section. Some
    # WebKit trees repeat a leaf beneath the term or value; ignore only those
    # repetitions and leave a crossed or changed value unmatched.
    values = [(row_text(node), node) for node in rows if node["role"] in VISIBLE_TEXT_ROLES
              and "VISIBLE" in node["states"] and row_text(node)]
    for index, (text, term) in enumerate(values):
        if text != label:
            continue
        following = next(((text, node) for text, node in values[index + 1:] if text != label), None)
        if following and following[0] == value:
            return term, following[1]
    return None


def read_confirmed_session(window, second, original, expected_files):
    reason = "attachment-session-confirmation"
    window.expect("Return to saved documents", reason=reason)
    selected = current_selection(second, original.packet_version)
    window.observe("The selected Browser documents match the reviewed Word attachments.", selected, reason=reason)
    require(selected_session_row(window.snapshot(), selected), reason)
    require(not controls(window.snapshot(), "Use these reviewed documents", BUTTONS), reason)
    window.observe(ATTACHMENT_SESSION, GOAL, second.title, "Reviewed version", "Unknown", reason=reason)

    reason = "attachment-session-files"
    labels = [re.compile(re.escape(name + " · ") + byte_label(size)) for name, size, _ in expected_files]
    for label in labels:
        def locate(rows):
            return summary_control(session_attachment_rows(rows), label, reason)

        focus_summary(window, locate, reason)
    section = session_attachment_rows(window.snapshot())
    selected_controls = [summary_control(section, label, reason) for label in labels]
    positions = [next(index for index, node in enumerate(section) if node is control) for control in selected_controls]
    require(positions[0] < positions[1], reason)

    def receipt(rows):
        return summary_control(session_attachment_rows(rows), "Listing and file details", reason)

    node = focus_summary(window, receipt, reason)
    if "EXPANDED" not in node["states"]:
        window.key("Return", reason)
    pairs = (("Requested vacancy", second.title), ("Employer", "Unknown"),
             ("Reviewed version", str(original.packet_version)), ("Saved", original.packet_time),
             ("Listing", second.url), ("Capture receipt", second.receipt_id), ("Capture operation", second.operation_id),
             ("Capture SHA-256", second.digest), ("Saved packet", original.packet_operation),
             *((name + " SHA-256", digest) for name, _, digest in expected_files))
    seen = set()

    def collect(rows, viewport):
        section = session_attachment_rows(rows)
        for label, value in pairs:
            matched = session_receipt_pair(section, label, value)
            if matched:
                for kind, node in zip(("label", "value"), matched):
                    if in_view(node, viewport):
                        seen.add((label, kind))

    window.scan(collect, lambda: len(seen) == 2 * len(pairs), reason)


def no_mail_form(rows):
    names = {"Gmail account", "Recipient email", "Application email published on the vacancy", "Subject", "Message",
             "Write your email", "Review application"}
    roles = set(BUTTONS + ENTRIES + SELECTS) | {"heading", "label"}
    return not any(node["role"] in roles and "VISIBLE" in node["states"] and names & text_values(node) for node in rows)


def verify_no_account(window):
    reason = "attachment-no-account"
    window.observe(ACCOUNT_GUIDANCE, reason=reason)
    window.expect("Go to Connections", reason=reason)
    require(no_mail_form(window.snapshot()), reason)


def review_attachments(window, first, second, original, expected_files, mark, *, handback=False):
    """Third cold launch: compare the original exports and explicitly adopt once."""
    validate_attachment_input(second, original, expected_files)
    earlier_goal(window)
    mark("attachment-goal-reopened")
    agent_open(window)
    expect_unselected_packet(window, first, second, "capture-agent-selection")
    mark("attachment-listing-still-selected")
    open_saved_attachment_version(window, first, second, original)
    mark("attachment-original-packet-reopened")

    window.click("Review Word attachments", "attachment-history")
    window.expect("Continue to Gmail in Agent", reason="attachment-history")
    packet_identity(window, second, first, "Review Word attachments")
    window.observe(SAVED_HEADING, "Saved operation · " + original.packet_operation, reason="attachment-identity")
    read_attachment_pair(window, original, expected_files)
    mark("attachment-word-pair-matched")

    window.click("Continue to Gmail in Agent", "attachment-session-offer")
    read_session_offer(window, second, original)
    mark("attachment-session-choice-offered")
    window.click("Use these reviewed documents", "attachment-session-confirmation")
    read_confirmed_session(window, second, original, expected_files)
    mark("attachment-session-pair-confirmed")
    verify_no_account(window)
    mark("attachment-no-account")
    if handback:
        return_to_saved_pair(window, first, second, original, expected_files, mark)


def return_to_saved_pair(window, first, second, original, expected_files, mark):
    validate_attachment_input(second, original, expected_files)
    focus = "attachment-handback-focus"
    version = "attachment-handback-version"
    pair = "attachment-handback-pair"
    confirmation = f"Returned to saved Version {original.packet_version}."
    window.focus("Return to saved documents", BUTTONS, focus)
    window.focused_in_view("Return to saved documents", BUTTONS, focus)
    window.key("Return", focus)
    # Wait passively for the actual read to finish before establishing focus.
    # Tab, scrolling and opening disclosures would invalidate this observation.
    window.expect("Review Word attachments", reason=focus)
    window.focused_in_view("Review Word attachments", BUTTONS, focus)
    mark("attachment-handback-focus")

    packet_identity(window, second, first, SAVED_HEADING)
    window.observe(confirmation, reason=version)
    require(packet_time(window) == original.packet_time, version)
    mark("attachment-handback-version")

    window.click("Review Word attachments", pair)
    window.expect("Back to saved version", reason=pair)
    packet_identity(window, second, first, "Review Word attachments")
    window.observe(SAVED_HEADING, "Saved operation · " + original.packet_operation, reason=pair)
    require(packet_time(window) == original.packet_time, pair)
    read_attachment_pair(window, original, expected_files)
    mark("attachment-handback-pair-matched")

    window.click("Back to saved version", version)
    window.expect("Review Word attachments", reason=focus)
    window.focused_in_view("Review Word attachments", BUTTONS, focus)
    window.observe(SAVED_HEADING, confirmation, GOAL, second.title, "Receipt " + second.receipt_id, reason=version)
    require(packet_time(window) == original.packet_time, version)
    require(not foreign_receipt_visible(window.snapshot(), first), version)
    mark("attachment-handback-returned")


def saved_search_packet_action(receipt):
    return f"{PACKET_ACTION} for {receipt.title}, from your browser, reference {receipt.receipt_id}"


def search_results_ready(rows, first, second):
    query = controls(rows, "Search terms for saved vacancies", ENTRIES)
    if len(query) != 1 or query[0]["text"] != LATER_SEARCH:
        return False
    visible = {value for node in rows if "VISIBLE" in node["states"] for value in text_values(node)}
    if (not {"Results for · " + LATER_SEARCH, "2 saved vacancies matched."} <= visible
            or {"Previous search results", "Results for · " + SEARCH, "Selected outside these results"} & visible):
        return False
    inspections = [node["name"] for node in rows if node["role"] in BUTTONS and "VISIBLE" in node["states"]
                   and node["name"].startswith(("View browser listing", "View saved listing"))]
    expected = [agent_inspect(first), agent_inspect(second)]
    return (len(set(expected)) == 2 and sorted(inspections) == sorted(expected)
            and all(len(controls(rows, name, BUTTONS)) == 1 for name in expected))


def search_listing_scope(rows, chosen, other):
    # The selected Agent assessment is still rendered below the personal
    # listing. Compare the listing's evidence inside its own visible section.
    reason = "saved-search-source"
    headings = [(index, row_text(node)) for index, node in enumerate(rows)
                if node["role"] == "heading" and "VISIBLE" in node["states"]]
    starts = [index for index, title in headings if title == chosen.title]
    require(len(starts) == 1, reason)
    ends = [index for index, title in headings if index > starts[0] and title == "Assessment for the selected vacancy"]
    require(len(ends) == 1, reason)
    scope = rows[starts[0]:ends[0]]
    require(len(controls(scope, "Back to saved results", BUTTONS)) == 1
            and len(controls(scope, saved_search_packet_action(chosen), BUTTONS)) == 1
            and not foreign_receipt_visible(scope, other), reason)
    return scope


def search_listing_pairs(receipt):
    return (("Goal", GOAL), ("Employer", "Not captured"), ("Source", "Lever public posting"),
            ("Original listing", receipt.url), ("Public posting ID", receipt.posting_id),
            ("Read in the browser", receipt.observed_at))


def search_listing_headings(receipt):
    return (receipt.title, "Reference " + receipt.receipt_id, "Saved listing loaded.", "Listing details",
            "The job description was not captured.")


def search_listing_marks(rows, viewport, chosen, other):
    scope = search_listing_scope(rows, chosen, other)
    available = {value for node in scope if node["role"] in VISIBLE_TEXT_ROLES and "VISIBLE" in node["states"]
                 for value in text_values(node)}
    require(set(search_listing_headings(chosen)) <= available, "saved-search-source")
    visible = {value for node in scope if node["role"] in VISIBLE_TEXT_ROLES and in_view(node, viewport)
               for value in text_values(node)}
    marks = {("heading", value) for value in search_listing_headings(chosen) if value in visible}
    for label, value in search_listing_pairs(chosen):
        pair = session_receipt_pair(scope, label, value)
        require(pair is not None, "saved-search-source")
        marks.update((label, kind) for kind, node in zip(("label", "value"), pair) if in_view(node, viewport))
    return marks


def read_search_listing(window, chosen, other):
    reason = "saved-search-source"
    window.expect("Back to saved results", reason=reason)
    window.expect(saved_search_packet_action(chosen), reason=reason)
    expected = {("heading", value) for value in search_listing_headings(chosen)} | {
        (label, kind) for label, _ in search_listing_pairs(chosen) for kind in ("label", "value")}
    seen = set()

    def collect(rows, viewport):
        seen.update(search_listing_marks(rows, viewport, chosen, other))

    window.scan(collect, lambda: seen == expected, reason)


def return_search_result(window, first, second, chosen):
    window.click("Back to saved results", "saved-search-return")
    window.wait(lambda rows: search_results_ready(rows, first, second), "saved-search-query")
    # The return itself must restore the matching reference. No Tab or other
    # input may manufacture the expected focus after the return.
    window.focused_in_view(agent_inspect(chosen), BUTTONS, "saved-search-focus")
    require(search_results_ready(window.snapshot(), first, second), "saved-search-result")


def verify_search_selection(window, first, second, original):
    reason = "saved-search-selection"
    expected = f"Selected reviewed version {original.packet_version} for {second.title}."

    def matches(rows):
        visible = {value for node in rows if "VISIBLE" in node["states"] for value in text_values(node)}
        return (search_results_ready(rows, first, second) and selected_reference(rows, second, first)
                and {expected, "1 confirmed fact"} <= visible)

    window.wait(matches, reason)
    window.observe("Assessment for the selected vacancy", "Reference " + second.receipt_id, expected,
                   "1 confirmed fact", reason=reason)
    require(matches(window.snapshot()), reason)


REVIEWED_SAVE = "Save both Word files"
REVIEWED_RESULT = "Saved CV.docx and Cover letter.docx in a new local folder."
REVIEWED_FOLDER = "Folder path for this visit"
REVIEWED_WORD_REASONS = {
    "reviewed-word-origin", "reviewed-word-digest-focus", "reviewed-word-save-focus",
    "reviewed-word-window", "reviewed-word-tab", "reviewed-word-save", "reviewed-word-folder",
}


def reviewed_folder_projection(rows, viewport, *, allow_clipped=False):
    reason = "reviewed-word-folder"
    labels = [row for row in rows if REVIEWED_FOLDER in text_values(row) and "VISIBLE" in row["states"]]
    headings = [row for row in labels if row["role"] == "heading"]
    fields = [row for row in labels if row["role"] in ENTRIES]
    require(len(headings) == len(fields) == 1, reason)
    field = fields[0]
    require({"VISIBLE", "FOCUSABLE", "ENABLED", "SENSITIVE"} <= field["states"]
            and "EDITABLE" not in field["states"], reason)
    path = field["text"]
    require(re.fullmatch(r"/(?:[A-Za-z0-9._ -]+/)*application-exports/packet-[A-Za-z0-9]+/Version 1", path)
            and not {".", ".."}.intersection(path.split("/")) and len(path) <= 1024, reason)
    if not in_view(field, viewport) or not in_view(headings[0], viewport):
        require(allow_clipped, reason)
        return None
    return field


def finish_reviewed_pair(window):
    reason = "attachment-digest-control"
    ready = False

    def collect(rows, viewport):
        nonlocal ready
        letter = attachment_sections(rows, reason)[1]
        digest = summary_control(letter, "SHA-256", reason)
        require({"FOCUSED", "FOCUSABLE", "VISIBLE", "ENABLED", "SENSITIVE"} <= digest["states"], reason)
        ready = in_view(digest, viewport)

    # The complete two-document sweep may end below the focused summary.
    # Restore its view without changing which control owns keyboard focus.
    window.scan(collect, lambda: ready, reason)


def reviewed_word_subject(window):
    return window.process.pid, window.generation, window.window


def reviewed_word_viewport(window, subject, boundary):
    from installed_desktop_window import CheckFailure

    foreground = boundary + "-foreground"
    require(reviewed_word_subject(window) == subject, foreground)
    try:
        window.active()
        expected = int(subject[2], 16)
    except (CheckFailure, OSError, TypeError, ValueError):
        raise CheckFailure(foreground) from None
    try:
        viewport = window.client()
    except (CheckFailure, OSError, TypeError, ValueError):
        raise CheckFailure(boundary + "-client") from None
    reviewed_word_keyboard(window, subject, boundary, expected)
    return viewport


def reviewed_word_keyboard(window, subject, boundary, expected):
    from installed_desktop_window import CheckFailure, input_command

    reason = boundary + "-keyboard"
    try:
        focused = input_command("xdotool", "getwindowfocus", reason=reason).strip()
    except (CheckFailure, OSError, TypeError, ValueError):
        raise CheckFailure(reason) from None
    require(reviewed_word_subject(window) == subject, boundary + "-foreground")
    require(focused.isascii() and focused.isdecimal() and int(focused) == expected, reason)


def reviewed_word_key(window, key, reason, boundary, subject, *, before_dispatch):
    from installed_desktop_window import CheckFailure

    def guard():
        reviewed_word_keyboard(window, subject, boundary, int(subject[2], 16))
        before_dispatch()

    try:
        window.key(key, reason, before_dispatch=guard)
    except CheckFailure as error:
        if str(error) == "window-identity":
            raise CheckFailure(boundary + "-foreground") from None
        raise


def reviewed_original(rows, cv, chosen, other, original):
    reason = "reviewed-word-origin"
    require(not foreign_receipt_visible(rows, other)
            and chosen.url.rsplit("/", 1)[-1] == chosen.posting_id, reason)
    semantic = [(index, row) for index, row in enumerate(rows)
                if row["role"] in ("heading", "paragraph") and "VISIBLE" in row["states"] and row_text(row)]

    def one(pattern, role):
        matches = [(index, row) for index, row in semantic if row["role"] == role and pattern.fullmatch(row_text(row))]
        require(len(matches) == 1, reason)
        return matches[0]

    review_index, _ = one(re.compile("Review Word attachments"), "heading")
    version_index, version = one(re.compile(re.escape(SAVED_HEADING)), "heading")
    header = [row for index, row in semantic if review_index <= index < version_index]
    require([(row["role"], row_text(row)) for row in header] == [
        ("heading", "Review Word attachments"), ("paragraph", GOAL + " · Browser"),
        ("heading", chosen.title), ("paragraph", "Captured " + chosen.observed_at),
        ("paragraph", "Receipt " + chosen.receipt_id), ("paragraph", chosen.url),
    ], reason)
    listing = summary_control(rows[review_index:version_index], "Original listing", reason)
    require(rows.index(header[-2]) < rows.index(listing) < rows.index(header[-1]), reason)
    saved_index, saved = one(re.compile(rf"Saved {STAMP} · evidence reviewed {STAMP}"), "paragraph")
    operation_index, operation = one(re.compile(r"Saved operation · .+"), "paragraph")
    require(version_index < saved_index < operation_index < rows.index(cv[0])
            and row_text(saved).startswith("Saved " + original.packet_time + " · evidence reviewed ")
            and row_text(operation) == "Saved operation · " + original.packet_operation, reason)
    return (*header, listing, version, saved, operation)


def reviewed_native(rows, reason):
    handles = tuple(row.get("native") for row in rows)
    require(all(isinstance(handle, tuple) and handle for handle in handles)
            and len(handles) == len(set(handles)), reason)
    return handles


def reviewed_save_proof(window, subject, chosen, other, original, expected_files, *, on_save, observer):
    origin_reason = "reviewed-word-origin"
    digest_reason = "reviewed-word-digest-focus"
    save_reason = "reviewed-word-save-focus"
    boundary = "reviewed-word-pre-return" if on_save else "reviewed-word-pre-tab"
    rows, observed_client = observer.snapshot(boundary)
    viewport = reviewed_word_viewport(window, subject, boundary)
    require(viewport == observed_client, boundary + "-client")
    saves = [row for row in rows if REVIEWED_SAVE in text_values(row) and "VISIBLE" in row["states"]]
    require(len(saves) == 1 and saves[0]["role"] in BUTTONS and row_text(saves[0]) == REVIEWED_SAVE
            and {"FOCUSABLE", "ENABLED", "SENSITIVE"} <= saves[0]["states"], save_reason)
    save = saves[0]
    cv, letter = attachment_sections(rows, origin_reason)
    origin = reviewed_original(rows, cv, chosen, other, original)
    digests = tuple(summary_control(section, "SHA-256", digest_reason) for section in (cv, letter))
    # Validate all revealed content again. The earlier sweep supplied
    # the visual evidence for paragraphs, labels and digests away from focus.
    attachment_observations(rows, viewport, original, expected_files, reason=origin_reason)
    target, reason = (save, save_reason) if on_save else (digests[1], digest_reason)
    require(owns_keyboard(rows, target)
            and {"FOCUSED", "FOCUSABLE", "VISIBLE", "ENABLED", "SENSITIVE"} <= target["states"]
            and in_view(target, viewport), reason)
    scrolled = [row for row in rows if row["role"] == "document web" and "SHOWING" not in row["states"]]
    if scrolled:
        require(len(scrolled) == 1 and "SHOWING" in target["states"]
                and rectangle_contains(viewport, target["rect"])
                and rectangle_contains(scrolled[0]["rect"], target["rect"]), reason)
    return (reviewed_native(origin, origin_reason), reviewed_native(digests, digest_reason),
            reviewed_native((save,), save_reason), viewport)


WORD_FILE_RECEIPT = "Word file save result"
WORD_FILE_RECEIPT_ROLES = frozenset(("section", "panel", "grouping", "landmark"))
WORD_FILE_PENDING = {"Checking the two reviewed Word files…", "Saving the two Word files on this device…"}


def reviewed_folder_receipt_carrier(rows, reason):
    carriers = [row for row in rows if row["role"] in WORD_FILE_RECEIPT_ROLES
                and WORD_FILE_RECEIPT in text_values(row)]
    require(len(carriers) == 1 and "VISIBLE" in carriers[0]["states"]
            and carriers[0]["name"] == WORD_FILE_RECEIPT, reason)
    return carriers[0]


def receipt_descendants(rows, parent):
    descendants = {parent["id"]}
    found = []
    for row in rows:
        if row["parent"] in descendants:
            descendants.add(row["id"])
            found.append(row)
    return found


def reviewed_folder_path(path):
    return (isinstance(path, str) and 0 < len(path) <= 1024 and path.startswith("/")
            and not any(ord(char) < 32 or 127 <= ord(char) <= 159
                        or char in "\u061c\u200e\u200f\u2028\u2029\u202a\u202b\u202c\u202d\u202e\u2066\u2067\u2068\u2069"
                        for char in path)
            and all(part not in ("", ".", "..") for part in path[1:].split("/"))
            and re.search(r"/application-exports/packet-[A-Za-z0-9]+/Version 1\Z", path) is not None)


def reviewed_folder_receipt_projection(rows, viewport, other, original):
    binding = "reviewed-word-folder-binding"
    status = "reviewed-word-folder-status"
    field_reason = "reviewed-word-folder-field"
    literal = "reviewed-word-folder-literal-text"
    visible = [row for row in rows if "VISIBLE" in row["states"]]
    require(not foreign_receipt_visible(rows, other), binding)

    def one(name, roles, reason=binding):
        candidates = [row for row in visible if (not roles or row["role"] in roles)
                      and name in text_values(row)]
        require(len(candidates) == 1, reason)
        return candidates[0]

    receipt = reviewed_folder_receipt_carrier(rows, binding)
    owned = receipt_descendants(rows, receipt)
    origin = [one("Review Word attachments", ("heading",)),
              one("Saved operation · " + original.packet_operation, ("paragraph",)),
              *(one(name, ("heading",)) for name in ATTACHMENT_NAMES)]
    require(all(row["native"][:2] == receipt["native"][:2] for row in origin), binding)
    try:
        parents = tree_index(rows)
    except ValueError:
        require(False, binding)
    origin_ids = {row["id"] for row in origin}
    branch = receipt
    while branch["parent"] is not None:
        branch = parents[branch["parent"]]
        if origin_ids <= {row["id"] for row in receipt_descendants(rows, branch)}:
            break
    require(origin_ids <= {row["id"] for row in receipt_descendants(rows, branch)}
            and branch["role"] not in ("application", "frame", "document web", "scroll pane"), binding)
    require(not any(row_text(row).startswith(("Kareero could not confirm the export.",
                                               "The reviewed Word files changed",
                                               "The files may already exist.")) for row in visible), status)
    statuses = [row for row in owned if row in visible and row["role"] in
                ("status", "status bar", "paragraph", "section-text", "text", "static", "section") and
                row_text(row) in WORD_FILE_PENDING | {REVIEWED_RESULT}]
    # A status and its text child may expose the same exact message.
    roots = [row for row in statuses if not any(row in receipt_descendants(rows, other_row)
                                              for other_row in statuses if row is not other_row)]
    require(len(roots) == 1 and all(row_text(row) == row_text(roots[0]) for row in statuses)
            and all(row["native"][:2] == receipt["native"][:2] for row in statuses), status)
    if row_text(roots[0]) in WORD_FILE_PENDING:
        require(not any(REVIEWED_FOLDER in text_values(row) for row in visible)
                and not any("Copy folder path" in text_values(row) for row in visible), status)
        return None

    label = one(REVIEWED_FOLDER, ("heading",), field_reason)
    field = one(REVIEWED_FOLDER, ENTRIES, field_reason)
    copy = one("Copy folder path", BUTTONS, field_reason)
    save = one("Word files saved", BUTTONS, field_reason)
    require(all(row in owned and row["native"][:2] == receipt["native"][:2]
                for row in (label, field, copy, save, *statuses))
            and label["parent"] == field["parent"] and field["labelled_by"] == REVIEWED_FOLDER
            and ("label_ids" not in field or field["label_ids"] == (label["id"],))
            and all(row.get("actual_parent", row["parent"]) == row["parent"]
                    for row in (label, field, copy, save, *statuses))
            and {"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"} <= field["states"]
            and "EDITABLE" not in field["states"] and in_view(label, viewport) and in_view(field, viewport),
            field_reason)
    require(reviewed_folder_path(field["text"]), literal)
    return field


def folder_receipt_plan(rows, proof):
    reason = "reviewed-word-origin"
    children = {}
    paths = {}
    index = tree_index(rows)
    for row in sorted(rows, key=lambda row: row["id"]):
        siblings = children.setdefault(row["parent"], [])
        paths[row["id"]] = (*paths.get(row["parent"], ()), len(siblings))
        siblings.append(row)
    region = reviewed_folder_receipt_carrier(rows, reason)
    anchors = set((*proof[0], *proof[1]))
    selected = [row for row in rows if row["native"] in anchors]
    require(len(selected) == len(anchors), reason)
    for section, summary in zip(attachment_sections(rows, reason), proof[1], strict=True):
        headings = [row for row in section if row["role"] == "heading" and row_text(row) in ATTACHMENT_NAMES]
        summaries = [row for row in section if row["native"] == summary]
        require(len(headings) == len(summaries) == 1, reason)
        index_after_summary = section.index(summaries[0]) + 1
        digests = [row for row in section[index_after_summary:] if row["role"] in VISIBLE_TEXT_ROLES
                   and "VISIBLE" in row["states"] and re.fullmatch(r"[a-f0-9]{64}", row_text(row))]
        require(len(digests) == 1, reason)
        selected.extend((headings[0], digests[0]))
    save = next((row for row in rows if row["native"] == proof[2][0]), None)
    require(save is not None and save["parent"] == region["id"]
            and save.get("actual_parent", save["parent"]) == region["id"], reason)
    expected = {}
    for row in [region, save, *selected]:
        pin_text = row in selected or row is region
        while row is not None:
            expected.setdefault(paths[row["id"]], (row["native"][:2], row["role"],
                                row["name"] if pin_text else None,
                                row["text"] if pin_text and row is not region else None))
            row = index[row["parent"]] if row["parent"] is not None else None
            pin_text = False
    return paths[region["id"]], tuple(expected.items()), paths[save["id"]]


def read_reviewed_folder(window, other, original, *, plan=None, subject=None, viewport=None):
    reason = "reviewed-word-folder"
    require(plan is not None and subject is not None and viewport is not None, reason)
    deadline = time.monotonic() + 15
    require(reviewed_word_viewport(window, subject, "reviewed-word-pre-return") == viewport, reason)
    result = folder_receipt_read(window, viewport, plan, other, original, deadline)
    require(reviewed_word_viewport(window, subject, "reviewed-word-pre-return") == viewport
            and time.monotonic() < deadline and reviewed_folder_path(result), reason)
    return result


def save_reviewed_word_files(window, first, second, original, expected_files, mark):
    subject = reviewed_word_subject(window)
    with reviewed_word_session(window) as observer:
        before = reviewed_save_proof(window, subject, second, first, original, expected_files,
                                     on_save=False, observer=observer)
        reviewed_word_key(window, "Tab", "reviewed-word-tab", "reviewed-word-pre-tab", subject,
                          before_dispatch=observer.before_tab)
        after = reviewed_save_proof(window, subject, second, first, original, expected_files,
                                    on_save=True, observer=observer)
        for retained, current, reason in zip(before, after, (
                "reviewed-word-origin", "reviewed-word-digest-focus", "reviewed-word-save-focus")):
            require(retained == current, reason)
        receipt_rows = getattr(observer, "receipt_rows", None)
        plan = folder_receipt_plan(receipt_rows, after) if receipt_rows is not None else None
        deadline = observer.finish()
    require(reviewed_word_viewport(window, subject, "reviewed-word-pre-return") == after[3],
            "reviewed-word-pre-return-client")
    def before_return():
        require(time.monotonic() < deadline, "reviewed-word-pre-return-reader-timeout")

    reviewed_word_key(window, "Return", "reviewed-word-save", "reviewed-word-pre-return", subject,
                      before_dispatch=before_return)
    mark("reviewed-word-save-activated")
    folder = read_reviewed_folder(window, first, original, plan=plan, subject=subject, viewport=after[3])
    mark("reviewed-word-folder-confirmed")
    return folder


def review_saved_search(window, first, second, original, expected_files, mark, *, save_word_files=False):
    """Fourth cold launch: deliberately search once and return to the original goal."""
    validate_attachment_input(second, original, expected_files)
    require(first.title == second.title and all(getattr(first, field) != getattr(second, field)
            for field in ("posting_id", "url", "receipt_id", "operation_id", "digest")), "saved-search-result")
    earlier_goal(window)
    window.expect("Search saved vacancies", reason="saved-search-query")
    mark("saved-search-goal-reopened")

    query = "saved-search-query"
    window.click("Search saved vacancies", query)
    window.expect("Search terms for saved vacancies", ENTRIES, query)
    window.type("Search terms for saved vacancies", LATER_SEARCH, query)
    window.click("Search saved vacancies", query)
    window.wait(lambda rows: search_results_ready(rows, first, second), query)
    window.observe("Results for · " + LATER_SEARCH, "2 saved vacancies matched.", reason=query)
    require(search_results_ready(window.snapshot(), first, second), "saved-search-result")
    mark("saved-search-query-completed")

    window.click(agent_inspect(first), "saved-search-result")
    read_search_listing(window, first, second)
    mark("saved-search-other-result-matched")
    return_search_result(window, first, second, first)
    mark("saved-search-other-returned")
    window.click(agent_inspect(second), "saved-search-result")
    read_search_listing(window, second, first)
    mark("saved-search-original-result-matched")

    packet = "saved-search-packet"
    personal = saved_search_packet_action(second)
    window.click(personal, packet)
    window.wait(original_history, packet)
    packet_identity(window, second, first, "Application packet")
    window.observe("Saved versions", "Latest · " + original.packet_time, reason=packet)
    require(original_history(window.snapshot()), packet)
    window.click("Open saved version 1", packet)
    window.expect("Review Word attachments", reason=packet)
    read_packet(window, second, first, SAVED_HEADING, first_fact=True)
    require(packet_time(window) == original.packet_time, packet)
    mark("saved-search-original-packet-reopened")

    files = "saved-search-files"
    window.click("Review Word attachments", files)
    window.expect("Back to saved version", reason=files)
    packet_identity(window, second, first, "Review Word attachments")
    window.observe(SAVED_HEADING, "Saved operation · " + original.packet_operation, reason=files)
    require(packet_time(window) == original.packet_time, files)
    read_attachment_pair(window, original, expected_files)
    if save_word_files:
        finish_reviewed_pair(window)
    mark("saved-search-word-pair-matched")
    folder = save_reviewed_word_files(window, first, second, original, expected_files, mark) if save_word_files else None

    window.click("Back to saved version", "saved-search-return")
    window.expect("Review Word attachments", reason="saved-search-return")
    window.focused_in_view("Review Word attachments", BUTTONS, "saved-search-focus")
    packet_identity(window, second, first, SAVED_HEADING)
    require(packet_time(window) == original.packet_time, packet)
    mark("saved-search-version-returned")

    window.click("Back to listing", "saved-search-return")
    window.expect(personal, reason="saved-search-return")
    window.focused_in_view(personal, BUTTONS, "saved-search-focus")
    read_search_listing(window, second, first)
    mark("saved-search-listing-returned")
    return_search_result(window, first, second, second)
    mark("saved-search-results-returned")
    verify_search_selection(window, first, second, original)

    window.click("Back to goal", "saved-search-return")
    window.expect("Open agent session", reason="saved-search-return")
    window.focused_in_view("Search saved vacancies", BUTTONS, "saved-search-focus")
    window.observe(GOAL, "Saved on this device", reason="saved-search-return")
    mark("saved-search-goal-returned")
    mark("saved-search-agent-selection-preserved")
    return folder
