from types import SimpleNamespace
import unittest

from installed_journey import JourneyFailure, run_visit

SAVED = "01234567-89ab-4cde-8fed-012345678901"
SOURCE = "01234567-89ab-4cde-8fed-012345678902"
COLLECTION = "01234567-89ab-4cde-8fed-012345678903"


def cut(phase, origin, with_operations=False):
    return SimpleNamespace(
        phase=phase, origin=origin,
        saved_operation=SAVED if with_operations else None,
        source_operation=SOURCE if with_operations else None,
    )


class KeyboardWindow:
    def __init__(self, *, reject=None):
        self.events = []
        self.reject = reject

    def observe(self, target, *, require_focus=False):
        self.events.append(("read", target, require_focus))
        if self.reject and self.reject(target, require_focus):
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

    def activate(self, target, *, scope_guard=None, confirm=False):
        self.events.append(("focused", target))
        if self.reject and self.reject(target, True):
            raise JourneyFailure("control")
        if scope_guard:
            scope_guard()
        if confirm:
            self.before_confirm()
        self.events.append(("return", target))

    def enter(self, target, value):
        self.events.append(("text", target, value))

    def toggle(self, target, checked):
        self.events.append(("toggle", target, checked))

    def before_confirm(self):
        self.events.append(("start-confirmation",))

    def returns(self):
        return [event[1].name for event in self.events if event[0] == "return"]


class InstalledJourneyTests(unittest.TestCase):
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
                acknowledged = KeyboardWindow()
                run_visit(acknowledged, "acknowledged", origin, cut("forgotten", origin, True))
                for window in (forgotten, acknowledged):
                    self.assertEqual("Open agent session" in window.returns(), origin == "opportunities")
                    self.assertIn(f"Check saved match reference {SAVED}", window.returns())
                    self.assertIn(f"Check source to verify reference {SOURCE}", window.returns())
                    self.assertNotIn("Search with Panta", window.returns())
                    self.assertNotIn("Save with this goal · Synthetic role · native-original", window.returns())
                self.assertIn("Confirm removal", forgotten.returns())
                self.assertNotIn("Forget retained search", acknowledged.returns())
                for window in (forgotten, acknowledged):
                    absent_cards = [event[1] for event in window.events
                                    if event[0] == "absent" and event[1].role == "button"
                                    and not isinstance(event[1].name, str)]
                    self.assertEqual(len(absent_cards), 1)
                    self.assertEqual(absent_cards[0].within, ())
                self.assertEqual(acknowledged.returns().count("Confirm removal of check reference"), 1)
                self.assertIn(f"Check source to verify reference {SOURCE}", acknowledged.returns()[
                    acknowledged.returns().index("Confirm removal of check reference") + 1:])

    def test_crossed_cut_refuses_before_using_the_window(self):
        for previous in (cut("preview", "agent"), cut("forgotten", "opportunities", True)):
            window = KeyboardWindow()
            with self.assertRaises(JourneyFailure):
                run_visit(window, "kept", "opportunities", previous)
            self.assertEqual(window.events, [])


if __name__ == "__main__":
    unittest.main()
