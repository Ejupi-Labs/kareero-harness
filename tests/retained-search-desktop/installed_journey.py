"""Keyboard-only visits to the original installed retained search."""

import re
from typing import Literal

from journey_protocol import JourneyFailure, PreviousCut, Target, Window, checked_task

Origin = Literal["opportunities", "agent"]
Phase = Literal["preview", "kept", "forgotten", "acknowledged"]
_TITLE = "Synthetic search workshop"
_AIM = "Search workshop"
_TERMS = "synthetic engineer"
_FILTERS = "All cantons · Any Swiss location · Internships only"
_UUID = r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
_PRIOR_PHASE = {"preview": None, "kept": "preview", "forgotten": "kept", "acknowledged": "forgotten"}
_SHELF_CARD = Target("article", "", anchor=Target("heading", _TERMS))
_SHELF_OPEN_NAME = re.compile(r"Open search for .+")
_SHELF_EMPTY = re.compile(r"No searches kept for this goal yet\.|Kareero could not check the retained searches for this goal\.")
_CHECK_PANEL = Target("region", f"Saved item checks for {_TITLE}")
_SAVED_ROW = Target("article", "Synthetic role", anchor=Target("heading", "Synthetic role"), own_title=True)
_SOURCE_ROW = Target("article", "Synthetic lead", anchor=Target("heading", "Synthetic lead"), own_title=True)

_TERMINAL_RESULT = Target("status", re.compile(
    rf"{_TERMS} · Search {_UUID} · (?:"
    r"Page 1 attempt recorded\. Whether it was sent is unknown\.|"
    r"Page 1 request withdrawn before sending\. The attempt still counts\.|"
    r"Page 1 request handed off for sending\. The result is unconfirmed\.|"
    r"Panta reported a rate limit on page 1\. This attempt still counts\.|"
    r"Page 1 returned a response without a usable result\. This attempt still counts\.)"
))


def _button(name: str, *within: Target) -> Target:
    return Target("button", name, within)


def _observe(window: Window, role: str, name: str, *within: Target) -> None:
    window.observe(Target(role, name, within))


def _fact(window: Window, label: str, value: str) -> None:
    window.observe(Target("definition", value, anchor=Target("term", label)))


def _create_goal(window: Window, aim: str, task: str, *, first_today: bool = False) -> None:
    checked_task(f"{task}-start", window.activate, _button("Create a goal"), first_today=first_today)
    checked_task(f"{task}-form", _observe, window, "heading", "Create a goal")
    checked_task(f"{task}-title", window.enter, Target("entry", "Goal title"), _TITLE)
    checked_task(f"{task}-write-aim", window.enter, Target("entry", "Aim (optional)"), aim)
    checked_task(f"{task}-save", window.activate, _button("Save goal"))
    checked_task(f"{task}-heading", _observe, window, "heading", _TITLE)
    checked_task(f"{task}-aim-heading", _observe, window, "heading", "Aim")
    checked_task(f"{task}-aim", _observe, window, "text", aim)
    checked_task(f"{task}-back", window.activate, _button("Back to Today"))


def _open_original(window: Window, origin: Origin, *, first_today: bool) -> None:
    checked_task("goal-open", window.activate, _button(f"Open goal, {_TITLE}, Most recent goal"),
                 first_today=first_today)
    checked_task("goal-heading", _observe, window, "heading", _TITLE)
    checked_task("goal-aim", _observe, window, "text", _AIM)
    checked_task("goal-other-aim", window.assert_absent, Target("text", "Other workshop"))
    if origin == "agent":
        checked_task("agent-open", window.activate, _button("Open agent session"))
        checked_task("agent-heading", _observe, window, "heading", "Agent session")
        checked_task("agent-source", window.activate, _button("Choose a source"))
        checked_task("agent-panta", window.activate, _button("Open Panta search"))


def _review_scope(window: Window, internship: bool) -> None:
    checked_task("review-heading", _observe, window, "heading", "Review your Panta request")
    checked_task("review-goal", _observe, window, "text", f"{_TITLE} · Panta")
    checked_task("review-terms", _fact, window, "Role terms", _TERMS)
    checked_task("review-size", _fact, window, "Results per page", "5")
    if internship:
        checked_task("review-engagement", _fact, window, "Engagement", "internship")
    else:
        checked_task("review-no-engagement", window.assert_absent, Target("term", "Engagement"))
    checked_task("review-no-canton", window.assert_absent, Target("term", "Canton"))
    checked_task("review-location", _observe, window, "text",
                 "Work location · Any Swiss location. Kareero applies this filter locally.")


def _review(window: Window, origin: Origin, internship: bool) -> None:
    if origin == "opportunities":
        checked_task("direct-panta", window.activate, _button("Open Panta search"))
    checked_task("search-heading", _observe, window, "heading", "Find Swiss vacancies")
    checked_task("search-terms", window.enter, Target("entry", "Role terms"), _TERMS)
    checked_task("search-internship", window.toggle, Target("checkbox", "Internships only"), internship)
    checked_task("search-keep", window.toggle, Target("checkbox", "Keep this search on this device"), True)
    checked_task("review-open", window.activate, _button("Review search"))
    _review_scope(window, internship)


def _page(window: Window, *, kept_visit: str | None = None) -> None:
    checks = (
        ("heading", "heading", "Page 1 result", ()),
        ("match", "heading", "Synthetic role", (_SAVED_ROW,)),
        ("source", "heading", "Synthetic lead", (_SOURCE_ROW,)),
        ("continuation", "text", "Panta reported another page. Only page 1 was requested.", ()),
    )
    for task, role, name, within in checks:
        if kept_visit is None:
            _observe(window, role, name, *within)
        else:
            context = (Target("heading", _TERMS), _TERMINAL_RESULT) if within else None
            checked_task(f"kept-{kept_visit}-{task}", window.observe,
                         Target(role, name, within, result_context=context))


def _destination_note(window: Window, row: Target, note: str, task: str) -> str:
    pattern = re.compile(rf"{re.escape(note)} Local reference ({_UUID})")
    observed = checked_task(task, window.observe, Target("text", pattern, (row,)))
    match = pattern.fullmatch(observed)
    if not match:
        raise JourneyFailure(f"{task}-unavailable")
    return match[1]


def _keep(window: Window) -> tuple[str, str]:
    confirm = _button("Search with Panta")

    def verify_confirmation_scope() -> None:
        _review_scope(window, True)
        checked_task("confirm-focus", window.observe, confirm, require_focus=True)

    checked_task("confirm-send", window.activate, confirm, scope_guard=verify_confirmation_scope, confirm=True)
    _page(window, kept_visit="first")
    checked_task("kept-open", window.activate, _button("Open retained search"))
    _page(window, kept_visit="opened")
    checked_task("kept-save", window.activate, _button("Save with this goal · Synthetic role · native-original", _SAVED_ROW))
    saved = _destination_note(window, _SAVED_ROW, "Saved with this goal.", "kept-save-reference")
    checked_task("kept-keep", window.activate, _button("Keep source to verify · Synthetic lead · native-unresolved", _SOURCE_ROW))
    source = _destination_note(window, _SOURCE_ROW, "Kept in Sources to verify. This is not a verified match.",
                               "kept-keep-reference")
    if saved == source:
        raise JourneyFailure("kept-references-repeated")
    return saved, source


def _reference_row(operation: str) -> Target:
    return Target("listitem", "", anchor=Target("text", f"Reference {operation}"))


def _check_destination(window: Window, operation: str, *, saved: bool) -> None:
    role = "saved match" if saved else "source to verify"
    result = "This match is currently saved with this goal." if saved else "This source is still kept for verification."
    row = _reference_row(operation)
    window.activate(_button(f"Check {role} reference {operation}", _CHECK_PANEL, row))
    _observe(window, "text", f"Last check · {result}", _CHECK_PANEL, row)


def _open_checks(window: Window) -> None:
    window.activate(_button("Check saved items"))
    _observe(window, "region", f"Saved item checks for {_TITLE}")


def _forget(window: Window, collection: str) -> None:
    expected = f"Open search for {_TERMS} · {collection}"

    def verify_original_shelf() -> None:
        # Count the original across the entire visible shelf and refuse any
        # different Open control, even one whose title differs from the fixture.
        window.observe(_button(expected), require_focus=True)
        other = re.compile(rf"(?!{re.escape(expected)}\Z)Open search for .+")
        window.assert_absent(Target("button", other))

    window.activate(_button(expected, _SHELF_CARD), scope_guard=verify_original_shelf)
    _page(window)
    window.activate(_button("Forget retained search"))
    _observe(window, "heading", "Review removal")
    for label, value in (("Saved goal", _TITLE), ("Search terms", _TERMS),
                         ("Filters", _FILTERS), ("Affected pages", "Only page 1")):
        _fact(window, label, value)
    window.activate(_button("Confirm removal"))
    _observe(window, "status", "Retained search removed.")
    _observe(window, "text", "No searches kept for this goal yet.")
    window.assert_absent(Target("button", _SHELF_OPEN_NAME))


def _acknowledge(window: Window, saved: str, source: str) -> None:
    # Checking the other row retires the first action offer. Check this exact
    # saved match again to obtain an acknowledgement bound to current status.
    _check_destination(window, saved, saved=True)
    owner = (_CHECK_PANEL, _reference_row(saved))
    window.activate(_button("Remove check reference", *owner))
    _observe(window, "text", "Remove this check reference? You will lose this way to check the choice.", *owner)
    window.activate(_button("Confirm removal of check reference", *owner))
    _observe(window, "status", "Check reference removed.")
    window.assert_absent(Target("text", f"Reference {saved}", (_CHECK_PANEL,)))
    _check_destination(window, source, saved=False)


def _operations(phase: Phase, origin: Origin, previous: PreviousCut | None) -> tuple[str, str] | None:
    prior = _PRIOR_PHASE[phase]
    if prior is None:
        if previous is not None:
            raise JourneyFailure("cut")
        return None
    if previous is None or previous.phase != prior or previous.origin != origin:
        raise JourneyFailure("cut")
    saved, source = previous.saved_operation, previous.source_operation
    if phase == "kept":
        if saved is not None or source is not None:
            raise JourneyFailure("cut")
        return None
    if not isinstance(saved, str) or not isinstance(source, str) or saved == source:
        raise JourneyFailure("cut")
    if not re.fullmatch(_UUID, saved) or not re.fullmatch(_UUID, source):
        raise JourneyFailure("cut")
    return saved, source


def _original_collection(previous: PreviousCut | None) -> str:
    history = getattr(previous, "_history", None)
    collection = str(getattr(history, "collection", ""))
    if not re.fullmatch(_UUID, collection):
        raise JourneyFailure("cut")
    return collection


def run_visit(
    window: Window, phase: Phase, origin: Origin, previous: PreviousCut | None = None,
) -> tuple[str, str] | None:
    """Prove one cold visit and privately return the kept match and source references."""
    if phase not in _PRIOR_PHASE or origin not in ("opportunities", "agent"):
        raise JourneyFailure("phase")
    try:
        operations = _operations(phase, origin, previous)
        collection = _original_collection(previous) if phase == "forgotten" else None
        checked_task("today", _observe, window, "heading", "Today")
        if phase == "preview":
            _create_goal(window, "Other workshop", "goal-old", first_today=True)
            checked_task("goal-old-today", _observe, window, "heading", "Today")
            _create_goal(window, _AIM, "goal-new")
            checked_task("goal-new-today", _observe, window, "heading", "Today")

        if phase in ("preview", "kept"):
            _open_original(window, origin, first_today=phase == "kept")
            _review(window, origin, internship=phase == "kept")
            if phase == "preview":
                checked_task("edit-open", window.activate, _button("Edit search"))
                checked_task("edit-heading", _observe, window, "heading", "Find Swiss vacancies")
                checked_task("edit-no-confirm", window.assert_absent, _button("Search with Panta"))
                return None
            return _keep(window)

        if operations is None:
            raise JourneyFailure("cut")
        saved, source = operations
        _open_original(window, "agent" if origin == "opportunities" else "opportunities", first_today=True)
        window.activate(_button("Retained Panta searches"))
        _observe(window, "heading", "Retained Panta searches")
        if phase == "acknowledged":
            window.observe(Target("text", _SHELF_EMPTY))
            window.assert_absent(Target("button", _SHELF_OPEN_NAME))
        _open_checks(window)
        _check_destination(window, saved, saved=True)
        _check_destination(window, source, saved=False)
        if collection is not None:
            _forget(window, collection)
        else:
            _acknowledge(window, saved, source)
    except JourneyFailure:
        raise
    except Exception:
        raise JourneyFailure("driver") from None
