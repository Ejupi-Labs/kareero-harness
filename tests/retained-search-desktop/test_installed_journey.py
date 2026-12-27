from types import SimpleNamespace
import unittest
from unittest.mock import patch
from uuid import UUID

from installed_journey import JourneyFailure, run_visit
import journey_protocol
from keyboard_window import KeyboardWindow as NativeKeyboardWindow
from test_keyboard_window import Driver, row

SAVED = "01234567-89ab-4cde-8fed-012345678901"
SOURCE = "01234567-89ab-4cde-8fed-012345678902"
COLLECTION = "01234567-89ab-4cde-8fed-012345678903"
OTHER_COLLECTION = "01234567-89ab-4cde-8fed-012345678904"
ORIGINAL_OPEN = f"Open search for synthetic engineer · {COLLECTION}"
OTHER_OPEN = f"Open search for synthetic engineer · {OTHER_COLLECTION}"
OTHER_TERMS = f"Open search for synthetic technician · {OTHER_COLLECTION}"


def cut(phase, origin, with_operations=False, collection=UUID(COLLECTION)):
    return SimpleNamespace(
        phase=phase, origin=origin,
        saved_operation=SAVED if with_operations else None,
        source_operation=SOURCE if with_operations else None,
        _history=SimpleNamespace(collection=collection) if with_operations else None,
    )


class KeyboardWindow:
    def __init__(self, *, reject=None, shelf=(ORIGINAL_OPEN,), after_removal=()):
        self.events = []
        self.first_today_targets = []
        self.reject = reject
        self.shelf = shelf
        self.after_removal = after_removal

    def shelf_matches(self, target):
        if target.role != "button":
            return ()
        if isinstance(target.name, str):
            return tuple(value for value in self.shelf if value == target.name)
        return tuple(value for value in self.shelf if target.name.fullmatch(value))

    def observe(self, target, *, require_focus=False):
        self.events.append(("read", target, require_focus))
        if self.reject and self.reject(target, require_focus):
            detail = getattr(self, "fault_detail", None)
            if detail is not None:
                raise journey_protocol.KeyboardFailure("observation", detail)
            raise JourneyFailure("observation")
        if isinstance(target.name, str):
            return target.name
        options = (
            f"Saved with this goal. Local reference {SAVED}",
            f"Kept in Sources to verify. This is not a verified match. Local reference {SOURCE}",
            f"Open search for synthetic engineer · {COLLECTION}",
            "No searches kept for this goal yet.",
        )
        return next(value for value in options if target.name.fullmatch(value))

    def assert_absent(self, target):
        self.events.append(("absent", target))
        if self.shelf_matches(target):
            raise JourneyFailure("observation")

    def activate(self, target, *, scope_guard=None, confirm=False, first_today=False):
        if first_today:
            self.first_today_targets.append(target.name)
        self.events.append(("focused", target))
        if self.reject and self.reject(target, True):
            raise JourneyFailure("control")
        label = target.name if isinstance(target.name, str) else target.name.pattern
        if label.startswith("Open search for ") and len(self.shelf_matches(target)) != 1:
            raise JourneyFailure("control")
        if scope_guard:
            scope_guard()
        if confirm:
            self.before_confirm()
        self.events.append(("return", target))
        if target.name == "Confirm removal":
            self.shelf = self.after_removal

    def enter(self, target, value):
        self.events.append(("text", target, value))

    def toggle(self, target, checked):
        self.events.append(("toggle", target, checked))

    def before_confirm(self):
        self.events.append(("start-confirmation",))

    def returns(self):
        return [event[1].name for event in self.events if event[0] == "return"]


class InstalledJourneyTests(unittest.TestCase):
    def test_startup_tab_offer_is_scoped_to_first_goal_in_each_visit(self):
        for origin in ("opportunities", "agent"):
            for phase, prior in (
                ("preview", None), ("kept", "preview"), ("forgotten", "kept"),
                ("acknowledged", "forgotten"),
            ):
                with self.subTest(origin=origin, phase=phase):
                    window = KeyboardWindow(shelf=() if phase == "acknowledged" else (ORIGINAL_OPEN,))
                    previous = None if prior is None else cut(prior, origin, prior != "preview")
                    run_visit(window, phase, origin, previous)
                    expected = ("Create a goal" if phase == "preview"
                                else "Open goal, Synthetic search workshop, Most recent goal")
                    self.assertEqual(window.first_today_targets, [expected])

    def test_initial_goals_and_nested_review_report_only_the_stopped_check(self):
        for origin in ("agent", "opportunities"):
            for phase, label, focus, reason in (
                ("preview", "Other workshop", False, "goal-old-aim-unavailable"),
                ("preview", "Search workshop", False, "goal-new-aim-unavailable"),
                ("preview", "synthetic engineer", False, "review-terms-unavailable"),
                ("kept", "synthetic engineer", False, "review-terms-unavailable"),
                ("kept", "Search with Panta", True, "confirm-focus-unavailable"),
            ):
                with self.subTest(origin=origin, phase=phase, reason=reason):
                    window = KeyboardWindow()
                    def reject(target, focused):
                        if (target.name, focused) != (label, focus):
                            return False
                        if focus:
                            return window.events[-1][0] == "read"
                        return True
                    window.reject = reject
                    window.fault_detail = "unavailable"
                    previous = cut("preview", origin) if phase == "kept" else None
                    with self.assertRaises(JourneyFailure) as failure:
                        run_visit(window, phase, origin, previous)
                    self.assertEqual(failure.exception.reason, reason)
                    self.assertNotIn(("start-confirmation",), window.events)
                    self.assertNotIn("Search with Panta", window.returns())

    def test_preview_has_one_review_dismissal_and_distinct_goal_aims(self):
        for origin in ("agent", "opportunities"):
            with self.subTest(origin=origin):
                window = KeyboardWindow()
                run_visit(window, "preview", origin)
                self.assertEqual(window.returns().count("Save goal"), 2)
                self.assertEqual(window.returns().count("Review search"), 1)
                self.assertEqual(window.returns().count("Edit search"), 1)
                self.assertNotIn("Search with Panta", window.returns())
                aims = [event[2] for event in window.events
                        if event[0] == "text" and event[1].name == "Aim (optional)"]
                self.assertEqual(aims, ["Other workshop", "Search workshop"])
                read = [event[1].name for event in window.events if event[0] == "read"]
                self.assertIn("Search workshop", read)

    def test_confirmation_records_one_focused_boundary_and_uses_original_row_controls(self):
        window = KeyboardWindow()
        observed = run_visit(window, "kept", "opportunities", cut("preview", "opportunities"))
        self.assertEqual(observed, (SAVED, SOURCE))
        events = window.events
        starts = [index for index, event in enumerate(events) if event[0] == "start-confirmation"]
        self.assertEqual(len(starts), 1)
        self.assertEqual(events[starts[0] + 1][0], "return")
        self.assertEqual(events[starts[0] + 1][1].name, "Search with Panta")
        exact_activations = [name for name in window.returns() if isinstance(name, str)]
        self.assertLess(exact_activations.index("Open retained search"),
                        exact_activations.index("Save with this goal · Synthetic role · native-original"))
        for label in ("Save with this goal · Synthetic role · native-original",
                      "Keep source to verify · Synthetic lead · native-unresolved"):
            matches = [event[1] for event in events if event[0] == "return" and event[1].name == label]
            self.assertEqual(len(matches), 1)
            self.assertEqual(matches[0].within[-1].role, "article")
            self.assertEqual(matches[0].within[-1].anchor.role, "heading")

    def test_rejects_wrong_goal_or_unfocused_confirmation_before_start(self):
        for blocked in ("Search workshop", "Search with Panta"):
            with self.subTest(blocked=blocked):
                window = KeyboardWindow(reject=lambda target, focus: target.name == blocked)
                with self.assertRaises(JourneyFailure):
                    run_visit(window, "kept", "agent", cut("preview", "agent"))
                self.assertNotIn(("start-confirmation",), window.events)
                self.assertNotIn("Save with this goal · Synthetic role · native-original", window.returns())

    def test_cold_visits_use_opposite_entry_and_never_repeat_destination_effects(self):
        for origin in ("opportunities", "agent"):
            with self.subTest(origin=origin):
                forgotten = KeyboardWindow()
                run_visit(forgotten, "forgotten", origin, cut("kept", origin, True))
                acknowledged = KeyboardWindow(shelf=())
                run_visit(acknowledged, "acknowledged", origin, cut("forgotten", origin, True))
                for window in (forgotten, acknowledged):
                    self.assertEqual("Open agent session" in window.returns(), origin == "opportunities")
                    self.assertIn(f"Check saved match reference {SAVED}", window.returns())
                    self.assertIn(f"Check source to verify reference {SOURCE}", window.returns())
                    self.assertNotIn("Search with Panta", window.returns())
                    self.assertNotIn("Save with this goal · Synthetic role · native-original", window.returns())
                self.assertIn(ORIGINAL_OPEN, forgotten.returns())
                self.assertIn("Confirm removal", forgotten.returns())
                self.assertNotIn("Forget retained search", acknowledged.returns())
                for window in (forgotten, acknowledged):
                    absent_cards = [event[1] for event in window.events
                                    if event[0] == "absent" and event[1].role == "button"
                                    and not isinstance(event[1].name, str)
                                    and event[1].name.fullmatch(ORIGINAL_OPEN)]
                    self.assertEqual(len(absent_cards), 1)
                    self.assertEqual(absent_cards[0].within, ())
                self.assertEqual(acknowledged.returns().count("Confirm removal of check reference"), 1)
                self.assertIn(f"Check source to verify reference {SOURCE}", acknowledged.returns()[
                    acknowledged.returns().index("Confirm removal of check reference") + 1:])

    def test_cold_forget_rejects_a_wrong_missing_or_extra_collection(self):
        for shelf in ((OTHER_OPEN,), (), (ORIGINAL_OPEN, OTHER_OPEN), (ORIGINAL_OPEN, OTHER_TERMS),
                      (ORIGINAL_OPEN, ORIGINAL_OPEN)):
            with self.subTest(shelf=shelf):
                window = KeyboardWindow(shelf=shelf)
                with self.assertRaises(JourneyFailure):
                    run_visit(window, "forgotten", "opportunities", cut("kept", "opportunities", True))
                self.assertNotIn("Forget retained search", window.returns())
                self.assertNotIn("Confirm removal", window.returns())
        for collection in (None, "invalid"):
            with self.subTest(collection=collection):
                window = KeyboardWindow()
                with self.assertRaises(JourneyFailure):
                    run_visit(window, "forgotten", "agent", cut("kept", "agent", True, collection))
                self.assertFalse(window.events)

    def test_absence_after_removal_refuses_a_remaining_search_with_different_terms(self):
        forgotten = KeyboardWindow(after_removal=(OTHER_TERMS,))
        with self.assertRaises(JourneyFailure):
            run_visit(forgotten, "forgotten", "opportunities", cut("kept", "opportunities", True))
        self.assertIn("Confirm removal", forgotten.returns())
        acknowledged = KeyboardWindow(shelf=(OTHER_TERMS,))
        with self.assertRaises(JourneyFailure):
            run_visit(acknowledged, "acknowledged", "opportunities", cut("forgotten", "opportunities", True))
        self.assertNotIn("Check saved items", acknowledged.returns())

    def test_crossed_cut_refuses_before_using_the_window(self):
        for previous in (cut("preview", "agent"), cut("forgotten", "opportunities", True)):
            window = KeyboardWindow()
            with self.assertRaises(JourneyFailure):
                run_visit(window, "kept", "opportunities", previous)
            self.assertEqual(window.events, [])



class KeptResultRefusals(unittest.TestCase):
    checkpoints = (
        "kept-first-heading", "kept-first-match", "kept-first-source", "kept-first-continuation",
        "kept-open", "kept-opened-heading", "kept-opened-match", "kept-opened-source", "kept-opened-continuation",
        "kept-save", "kept-save-reference", "kept-keep", "kept-keep-reference",
    )

    def test_exact_input_prefix_stops_at_each_kept_result_checkpoint(self):
        for origin in ("opportunities", "agent"):
            previous = cut("preview", origin)
            baseline = KeyboardWindow()
            self.assertEqual(run_visit(baseline, "kept", origin, previous), (SAVED, SOURCE))
            start = next(index for index, event in enumerate(baseline.events)
                         if event[0] == "return" and event[1].name == "Search with Panta") + 1
            targets = [(index, event) for index, event in enumerate(baseline.events[start:], start)
                       if event[0] in ("read", "focused")]
            self.assertEqual(len(targets), len(self.checkpoints))
            for task, (index, event) in zip(self.checkpoints, targets, strict=True):
                details = ("no-match", "ambiguous", "unavailable") if event[0] == "read" else ("reach", "recheck")
                for detail in details:
                    with self.subTest(origin=origin, task=task, detail=detail):
                        failure = journey_protocol.KeyboardFailure(
                            "observation" if event[0] == "read" else "control", detail)
                        window = KeyboardWindow()

                        def stop(target, focused):
                            if len(window.events) == index + 1:
                                self.assertEqual(target, event[1])
                                raise failure
                            return False

                        window.reject = stop
                        with self.assertRaises(JourneyFailure) as seen:
                            run_visit(window, "kept", origin, previous)
                        self.assertEqual(seen.exception.reason, f"{task}-{detail}")
                        self.assertEqual(window.events, baseline.events[:index + 1])
                        self.assertEqual(window.events.count(("start-confirmation",)), 1)

    def test_each_local_reference_requires_its_own_exact_distinct_result(self):
        class References(KeyboardWindow):
            def observe(self, target, *, require_focus=False):
                value = super().observe(target, require_focus=require_focus)
                if value.startswith("Saved with this goal.") and damage == "missing":
                    return "Saved with this goal."
                if value.startswith("Kept in Sources") and damage == "repeated":
                    return value.replace(SOURCE, SAVED)
                return value

        for origin in ("opportunities", "agent"):
            for damage, reason in (("missing", "kept-save-reference-unavailable"),
                                   ("repeated", "kept-references-repeated")):
                with self.subTest(origin=origin, damage=damage):
                    window = References()
                    with self.assertRaises(JourneyFailure) as seen:
                        run_visit(window, "kept", origin, cut("preview", origin))
                    self.assertEqual(seen.exception.reason, reason)
                    self.assertEqual(window.events.count(("start-confirmation",)), 1)
                    self.assertEqual(any("Keep source to verify" in name for name in window.returns()),
                                     damage == "repeated")


class ResultFrameWindow(KeyboardWindow):
    titles = ("Synthetic role", "Synthetic lead")
    actions = ("Save with this goal · Synthetic role · native-original",
               "Keep source to verify · Synthetic lead · native-unresolved")
    acknowledgements = (
        f"Saved with this goal. Local reference {SAVED}",
        f"Kept in Sources to verify. This is not a verified match. Local reference {SOURCE}",
    )

    def __init__(self, *, visit="first", title="Synthetic role", defect=None):
        super().__init__()
        self.visit = visit
        self.title = title
        self.defect = defect
        self.frames = []
        self.native_returns = []

    def frame(self, target, action=None):
        visit = "opened" if "Open retained search" in self.returns() else "first"
        nodes = [row((), "frame"), row((0,), "document web"), row((0, 0), "section"),
                 row((0, 0, 0), "heading", "synthetic engineer"),
                 row((0, 0, 1), "heading", "Page 1 result")]
        fault = self.defect if visit == self.visit else None
        if fault in ("non-page", "foreign-terminal", "duplicate-terminal", "hidden-terminal") and target.name == self.title:
            terminal = (0, 1, 0) if fault == "foreign-terminal" else (0, 0, 2)
            result = f"synthetic engineer · Search {COLLECTION} · Page 1 attempt recorded. Whether it was sent is unknown."
            visible = fault != "hidden-terminal"
            nodes.append(row(terminal, "status bar", result, showing=visible, visible=visible))
            if fault == "duplicate-terminal":
                nodes.append(row((0, 0, 3), "status bar", result))
        else:
            nodes.append(row((0, 0, 2), "paragraph", "Panta reported another page. Only page 1 was requested."))
            for index, (title, control, status) in enumerate(
                zip(self.titles, self.actions, self.acknowledgements, strict=True), start=3
            ):
                path = (0, 0, index)
                kind = fault if self.title == title else None
                name = {"anonymous": "", "wrong-name": "Another listing"}.get(kind, title)
                # The exact action and acknowledgment exist in every frame.
                # A lookalike or neighbor's carrier cannot prove their ownership.
                owner_role = "section" if kind == "wrong-role" else "article"
                label = {}
                if kind in (None, "crossed-label", "nested-action"):
                    label_path = (0, 1, 2) if kind == "crossed-label" else (*path, 0)
                    label = dict(labelled_by=title, label_path=label_path)
                elif kind == "unavailable":
                    label = dict(labelled_by="Another listing")
                nodes.append(row(path, owner_role, name, **label))
                if kind == "crossed-label":
                    nodes.append(row((0, 1, 2), "heading", title))
                if kind not in ("missing", "hidden-title"):
                    nodes.append(row((0, 1, 2) if kind == "foreign-title" else (*path, 0), "heading", title))
                if kind == "hidden-title":
                    nodes.append(row((*path, 0), "heading", title, visible=False, showing=False))
                if kind == "ambiguous":
                    duplicate = (0, 0, 6)
                    nodes.extend((row(duplicate, "article", title), row((*duplicate, 0), "heading", title)))
                if kind == "foreign-action":
                    nodes.append(row((0, 1, 3), "button", control, focused=control == action))
                elif kind == "nested-action":
                    nodes.append(row((*path, 1), "article", "Another listing"))
                    nodes.append(row((*path, 1, 0), "button", control, focused=control == action))
                else:
                    nodes.append(row((*path, 1), "button", control, focused=control == action))
                nodes.append(row((0, 1, 4) if kind == "foreign-reference" else (*path, 2), "paragraph", status))
        driver = Driver(*nodes)
        now = 0.0

        def advance(duration):
            nonlocal now
            now += duration

        polls = 0
        read = driver.snapshot

        def snapshot():
            nonlocal polls
            polls += 1
            return read()

        driver.snapshot = snapshot
        window = NativeKeyboardWindow(driver, self.before_confirm, observation_timeout=0.01)
        try:
            with patch("keyboard_window.monotonic", side_effect=lambda: now), patch("keyboard_window.sleep", side_effect=advance):
                return window.activate(target) if action else window.observe(target)
        finally:
            self.frames.append((visit, target.name, polls))
            self.native_returns.extend(driver.keys)

    def observe(self, target, *, require_focus=False):
        result = super().observe(target, require_focus=require_focus)
        if target.name in (*self.titles, "Page 1 result") or any(
            result == reference for reference in self.acknowledgements
        ):
            return self.frame(target)
        return result

    def activate(self, target, **kwargs):
        if target.name in self.actions:
            self.frame(target, action=target.name)
        return super().activate(target, **kwargs)


class NativeResultOwnership(unittest.TestCase):
    def test_both_entry_routes_bind_each_named_article_on_first_and_reopened_result(self):
        for origin in ("opportunities", "agent"):
            with self.subTest(origin=origin):
                window = ResultFrameWindow()
                self.assertEqual(run_visit(window, "kept", origin, cut("preview", origin)), (SAVED, SOURCE))
                self.assertEqual(window.events.count(("start-confirmation",)), 1)
                self.assertEqual(window.returns().count("Search with Panta"), 1)
                self.assertEqual(window.native_returns, ["Return", "Return"])
                for visit in ("first", "opened"):
                    self.assertEqual([frame for frame in window.frames
                                      if frame[0] == visit and frame[1] in window.titles],
                                     [(visit, title, 1) for title in window.titles])

    def test_complete_frame_refusal_stops_at_the_first_missing_row(self):
        for origin in ("opportunities", "agent"):
            for visit in ("first", "opened"):
                for title, task in zip(ResultFrameWindow.titles, ("match", "source"), strict=True):
                    for defect, reason in (
                        ("anonymous", "article-owner"), ("wrong-name", "article-owner"),
                        ("wrong-role", "article-owner"), ("foreign-title", "article-owner"),
                        ("crossed-label", "article-owner"),
                        ("missing", "title-missing"), ("hidden-title", "title-missing"),
                        ("non-page", "non-page"), ("foreign-terminal", "title-missing"),
                        ("duplicate-terminal", "title-missing"), ("hidden-terminal", "title-missing"),
                        ("ambiguous", "ambiguous"), ("unavailable", "unavailable"),
                    ):
                        with self.subTest(origin=origin, visit=visit, task=task, defect=defect):
                            window = ResultFrameWindow(visit=visit, title=title, defect=defect)
                            with self.assertRaises(JourneyFailure) as failure:
                                run_visit(window, "kept", origin, cut("preview", origin))
                            self.assertEqual(failure.exception.reason, f"kept-{visit}-{task}-{reason}")
                            self.assertEqual(window.events.count(("start-confirmation",)), 1)
                            self.assertEqual(window.returns().count("Search with Panta"), 1)
                            self.assertEqual(window.returns().count("Open retained search"), int(visit == "opened"))
                            self.assertEqual(window.native_returns, [])
                            self.assertEqual(window.frames[-1], (visit, title, 1))

    def test_neighbor_action_and_acknowledgement_are_refused_under_the_original_owner(self):
        for origin in ("opportunities", "agent"):
            for title, task, action in zip(ResultFrameWindow.titles, ("save", "keep"),
                                           ResultFrameWindow.actions, strict=True):
                for defect, suffix in (("foreign-action", ""), ("nested-action", ""),
                                       ("foreign-reference", "-reference")):
                    with self.subTest(origin=origin, task=task, defect=defect):
                        window = ResultFrameWindow(visit="opened", title=title, defect=defect)
                        with self.assertRaises(JourneyFailure) as failure:
                            run_visit(window, "kept", origin, cut("preview", origin))
                        self.assertEqual(failure.exception.reason, f"kept-{task}{suffix}-no-match")
                        self.assertEqual(window.returns().count(action), int(defect == "foreign-reference"))
                        self.assertEqual(window.returns().count("Search with Panta"), 1)

    def test_new_refusals_are_closed_to_the_retained_row_tasks(self):
        for origin in ("opportunities", "agent"):
            for visit in ("first", "opened"):
                for suffix in ("title-missing", "article-owner", "non-page"):
                    for task in ("match", "source"):
                        reason = f"kept-{visit}-{task}-{suffix}"
                        self.assertTrue(journey_protocol.accepts_diagnostic("kept", reason, origin))
                        for phase in ("preview", "forgotten", "acknowledged"):
                            self.assertFalse(journey_protocol.accepts_diagnostic(phase, reason, origin))
                    self.assertFalse(journey_protocol.accepts_diagnostic(
                        "kept", f"kept-{visit}-heading-{suffix}", origin))
                self.assertTrue(journey_protocol.accepts_diagnostic("kept", f"kept-{visit}-match-no-match", origin))

if __name__ == "__main__":
    unittest.main()
