import re
import unittest

from journey_protocol import JourneyFailure, Target
from keyboard_window import KeyboardWindow


def row(path, role, name="", *, text="", identity=None, focused=False, showing=True,
        rect=(10, 10, 40, 20), enabled=True, visible=True, **extra):
    states = {"VISIBLE"} if visible else set()
    if showing:
        states.add("SHOWING")
    if focused:
        states.add("FOCUSED")
    if enabled:
        states.update(("ENABLED", "SENSITIVE"))
    return dict(path=path, role=role, name=name, text=text, states=states,
                identity=identity if identity is not None else path, rect=rect,
                labelled_by=None, xml_roles="") | extra


class Driver:
    def __init__(self, *rows, complete=True):
        self.rows = list(rows)
        self.complete = complete
        self.keys = []
        self.after_tab = None
        self.after_space = None
        self.after_text = None
        self.typed = []

    def snapshot(self):
        rows = [r | {"states": set(r["states"])} for r in self.rows]
        if self.complete:
            paths = {r["path"] for r in rows}
            prefixes = {path[:n] for path in paths for n in range(len(path))} | {()}
            rows.extend(row(path, "frame" if path == () else "section")
                        for path in sorted(prefixes - paths))
        return rows

    def client(self):
        return (0, 0, 100, 100)

    def key(self, key):
        self.keys.append(key)
        if key == "Tab" and self.after_tab:
            self.after_tab()
        if key == "space" and self.after_space:
            self.after_space()

    def type_text(self, value):
        self.typed.append(value)
        if self.after_text:
            self.after_text(value)


class NativeKeyboardTests(unittest.TestCase):
    def setUp(self):
        from unittest.mock import patch

        # Give an immediate, complete observation time to finish. A missing
        # target consumes the single remaining interval without a wall clock.
        self.now = 0.0
        self.enterContext(patch("keyboard_window.monotonic", side_effect=lambda: self.now))
        self.enterContext(patch("keyboard_window.sleep", side_effect=self.advance))

    def advance(self, seconds):
        self.now += seconds

    def window(self, driver, boundary=lambda: None):
        return KeyboardWindow(driver, boundary, observation_timeout=0.01, tab_limit=4)

    def test_nested_document_follows_settings_and_reaches_the_original_goal_button(self):
        target = Target("button", "Create a goal")
        ancestors = [row((), "frame", focused=True), row((0,), "scroll pane", focused=True),
                     row((0, 0), "document web", focused=True)]
        leaves = [row((0, 0, index), role, name, focused=index == 0) for index, (role, name) in
                  enumerate((("heading", "Today"), ("push button", "Settings"), ("button", target.name)))]
        driver = Driver(*ancestors, *leaves, complete=False)
        def advance():
            previous = len(driver.keys) - 1
            leaves[previous]["states"].remove("FOCUSED")
            leaves[previous + 1]["states"].add("FOCUSED")
        driver.after_tab = advance
        self.window(driver).activate(target)
        self.assertEqual(driver.keys, ["Tab", "Tab", "Return"])

    def test_invalid_focused_ancestry_stops_without_another_key(self):
        target = Target("button", "Create a goal")
        for fault in ("no-root", "missing-prefix", "duplicate-path", "duplicate-object",
                      "absent-id", "editable", "other-owner", "other-frame", "impostor", "container-only"):
            with self.subTest(fault=fault):
                root = row((), "frame", focused=True)
                outer = row((0,), "scroll pane", focused=True)
                document = row((0, 0), "document web", focused=True)
                leaf = row((0, 0, 0), "heading", "Today", focused=True)
                action = row((0, 0, 1), "button", target.name)
                nodes = [root, outer, document, leaf, action]
                if fault == "no-root":
                    nodes.remove(root)
                elif fault == "missing-prefix":
                    nodes.remove(outer)
                elif fault == "duplicate-path":
                    nodes.append(row((0,), "panel"))
                elif fault == "duplicate-object":
                    action["identity"] = outer["identity"]
                elif fault == "absent-id":
                    document["identity"] = None
                elif fault == "editable":
                    outer["states"].add("EDITABLE")
                elif fault == "other-owner":
                    nodes.append(row((0, 0, 2), "button", "Competing focus", focused=True))
                elif fault == "other-frame":
                    outer["role"] = "frame"
                elif fault == "impostor":
                    document.update(role="heading", xml_roles="document")
                else:
                    leaf["states"].discard("FOCUSED")
                driver = Driver(*nodes, complete=False)
                with self.assertRaises(JourneyFailure):
                    self.window(driver).activate(target)
                self.assertEqual(driver.keys, [])

    def test_repeated_leaf_and_disputed_final_document_refuse(self):
        target = Target("button", "Create a goal")
        root = row((), "frame")
        document = row((0,), "document web", focused=True)
        settings = row((0, 0), "button", "Settings", focused=True)
        action = row((0, 1), "button", target.name)
        driver = Driver(root, document, settings, action, complete=False)
        with self.assertRaises(JourneyFailure):
            self.window(driver).activate(target)
        self.assertEqual(driver.keys, ["Tab"])

        settings["states"].discard("FOCUSED")
        action["states"].add("FOCUSED")
        driver.keys.clear()
        with self.assertRaises(JourneyFailure):
            self.window(driver).activate(target, scope_guard=lambda: driver.rows.remove(document))
        self.assertEqual(driver.keys, [])

    def test_another_frame_cannot_take_over_between_traversal_keys(self):
        target = Target("button", "Create a goal")
        for destination in ("Settings", target.name):
            with self.subTest(destination=destination):
                root = row((), "frame")
                document = row((0,), "document web", focused=True)
                first = row((0, 0), "heading", "Today", focused=True)
                settings = row((0, 1), "button", "Settings")
                action = row((0, 2), "button", target.name)
                driver = Driver(root, document, first, settings, action, complete=False)

                def replace_frame():
                    first["states"].discard("FOCUSED")
                    root["identity"] = "replacement"
                    next_row = action if destination == target.name else settings
                    next_row["states"].add("FOCUSED")

                driver.after_tab = replace_frame
                with self.assertRaises(JourneyFailure):
                    self.window(driver).activate(target)
                self.assertEqual(driver.keys, ["Tab"])

    def test_final_read_cannot_rebind_the_focused_leaf_to_a_replacement_ancestor(self):
        target = Target("button", "Create a goal")
        for ancestor in ("frame", "document"):
            with self.subTest(ancestor=ancestor):
                root = row((), "frame")
                document = row((0,), "document web", focused=True)
                action = row((0, 0), "button", target.name, focused=True)
                driver = Driver(root, document, action, complete=False)
                def replace():
                    (root if ancestor == "frame" else document)["identity"] = "replacement"
                with self.assertRaises(JourneyFailure):
                    self.window(driver).activate(target, scope_guard=replace)
                self.assertEqual(driver.keys, [])

    def test_create_a_goal_accepts_either_native_button_role_exactly_once(self):
        target = Target("button", "Create a goal")
        for native in ("button", "push button"):
            with self.subTest(native=native):
                start = row((0,), "heading", "Today", focused=True)
                action = row((1,), native, target.name)
                driver = Driver(start, action)

                def advance():
                    start["states"].discard("FOCUSED")
                    action["states"].add("FOCUSED")

                driver.after_tab = advance
                self.window(driver).activate(target)
                self.assertEqual(driver.keys, ["Tab", "Return"])

    def test_create_a_goal_rejects_mixed_rivals_and_role_lookalikes(self):
        target = Target("button", "Create a goal")
        original = row((0,), "push button", target.name, focused=True)
        for native in ("label", "push button menu", "toggle button", "menu item", "panel", "text"):
            with self.subTest(native=native):
                driver = Driver(row((0,), native, target.name, focused=True, xml_roles="button"))
                with self.assertRaises(JourneyFailure):
                    self.window(driver).activate(target)
                self.assertEqual(driver.keys, [])
        rival = row((1,), "button", target.name)
        driver = Driver(original, rival)
        with self.assertRaises(JourneyFailure):
            self.window(driver).activate(target)
        self.assertEqual(driver.keys, [])

    def test_current_native_button_must_belong_to_the_original_visible_owner(self):
        owner = Target("region", "Today")
        target = Target("button", "Create a goal", (owner,))
        for condition in ("hidden", "disabled", "clipped", "blurred", "crossed", "unreadable"):
            with self.subTest(condition=condition):
                parent = row((0,), "section", labelled_by="Today", xml_roles="region")
                action = row((0, 0), "button", target.name, focused=True)
                driver = Driver(parent, action)

                def change():
                    if condition == "crossed":
                        parent["labelled_by"] = "Another goal"
                    elif condition == "clipped":
                        action["rect"] = (95, 10, 40, 20)
                    elif condition == "unreadable":
                        driver.rows.clear()
                    else:
                        state = {"hidden": "SHOWING", "disabled": "ENABLED", "blurred": "FOCUSED"}
                        action["states"].remove(state[condition])

                with self.assertRaises(JourneyFailure) as failure:
                    self.window(driver).activate(target, scope_guard=change)
                self.assertEqual(failure.exception.detail, "recheck")
                self.assertEqual(driver.keys, [])

    def test_observation_failures_classify_the_same_acquired_frame(self):
        target = Target("heading", "expected")
        match = row((0,), "heading", "expected")
        for rows, absence, detail in (
            ([match, match], False, "inventory"),
            ([row((0,), "heading", "expected", text="disputed")], False, "unavailable"),
            ([row((0,), "heading", "other")], False, "no-match"),
            ([match, row((1,), "heading", "expected")], False, "ambiguous"),
            ([match], True, "present"),
        ):
            with self.subTest(detail=detail):
                driver = Driver(*rows)
                window = self.window(driver)
                with self.assertRaises(JourneyFailure) as failure:
                    (window.assert_absent if absence else window.observe)(target)
                self.assertEqual(failure.exception.detail, detail)
                self.assertEqual(driver.keys, [])

    def test_keyboard_failure_distinguishes_reach_recheck_and_changed_value(self):
        field = Target("entry", "label")
        initial = row((0,), "entry", "label", focused=True)
        initial["states"].add("EDITABLE")
        refused = initial | {"states": initial["states"] - {"FOCUSED"}}
        reaching = Driver(refused)
        with self.assertRaises(JourneyFailure) as failure:
            self.window(reaching).enter(field, "new")
        self.assertEqual(failure.exception.detail, "reach")
        self.assertEqual(reaching.typed, [])
        changed = Driver(initial)
        with self.assertRaises(JourneyFailure) as failure:
            self.window(changed).enter(field, "new")
        self.assertEqual(failure.exception.detail, "changed")
        self.assertEqual(changed.keys, ["ctrl+a"])
        control = Target("button", "send")
        driver = Driver(row((0,), "push button", "send", focused=True))
        with self.assertRaises(JourneyFailure) as failure:
            self.window(driver).activate(control, confirm=True,
                scope_guard=lambda: driver.rows.clear())
        self.assertEqual(failure.exception.detail, "recheck")
        self.assertEqual(driver.keys, [])

    def test_exact_owner_matches_only_ordered_real_ancestry(self):
        driver = Driver(
            row((0,), "section", labelled_by="Checked items", xml_roles="region"),
            row((0, 1), "list item"),
            row((0, 1, 0), "paragraph", text="Reference One"),
            row((0, 1, 1), "push button", "Check", focused=True),
            row((0, 2), "list item"),
            row((0, 2, 0), "paragraph", text="Reference Two"),
            row((0, 2, 1), "push button", "Check"),
        )
        panel = Target("region", "Checked items")
        owner = Target("listitem", "", anchor=Target("text", "Reference One"))
        window = self.window(driver)
        with self.assertRaises(JourneyFailure):
            window.activate(Target("button", "Check", (owner, panel)))
        window.activate(Target("button", "Check", (panel, owner)))
        self.assertEqual(driver.keys.count("Return"), 1)

    def test_duplicate_controls_refuse_before_return_even_with_one_focused(self):
        driver = Driver(row((0,), "push button", "Continue", focused=True),
                        row((1,), "push button", "Continue", showing=False))
        with self.assertRaises(JourneyFailure):
            self.window(driver).activate(Target("button", "Continue"))
        self.assertNotIn("Return", driver.keys)

    def test_semantic_observation_can_be_offscreen_but_control_must_be_inside_client(self):
        driver = Driver(row((0,), "paragraph", text="Original aim", showing=False, rect=None),
                        row((1,), "push button", "Continue", focused=True, rect=(90, 90, 20, 20)))
        window = self.window(driver)
        self.assertEqual(window.observe(Target("text", "Original aim")), "Original aim")
        with self.assertRaises(JourneyFailure):
            window.activate(Target("button", "Continue"))
        self.assertNotIn("Return", driver.keys)

    def test_reaches_by_tab_and_calls_boundary_once_before_return(self):
        driver = Driver(row((0,), "push button", "Other", focused=True),
                        row((1,), "push button", "Confirm"))
        def focus():
            driver.rows[0]["states"].discard("FOCUSED")
            driver.rows[1]["states"].add("FOCUSED")
        driver.after_tab = focus
        original_snapshot = driver.snapshot
        def snapshot():
            driver.keys.append("native-read")
            return original_snapshot()
        driver.snapshot = snapshot
        window = self.window(driver, lambda: driver.keys.append("boundary"))
        window.activate(Target("button", "Confirm"), scope_guard=lambda: driver.keys.append("scope"), confirm=True)
        self.assertEqual(driver.keys.count("Tab"), 1)
        self.assertEqual(driver.keys[-4:], ["scope", "native-read", "boundary", "Return"])

    def test_stale_focus_or_replaced_control_refuses_after_guard_callback(self):
        for changed in ("identity", "focus"):
            with self.subTest(changed=changed):
                driver = Driver(row((0,), "push button", "Confirm", focused=True))
                def replace():
                    if changed == "identity":
                        driver.rows[0]["identity"] = "replacement"
                    else:
                        driver.rows[0]["states"].discard("FOCUSED")
                with self.assertRaises(JourneyFailure):
                    self.window(driver, lambda: driver.keys.append("boundary")).activate(
                        Target("button", "Confirm"), scope_guard=replace, confirm=True,
                    )
                self.assertNotIn("boundary", driver.keys)
                self.assertNotIn("Return", driver.keys)

    def test_duplicate_or_crossed_description_values_refuse(self):
        target = Target("definition", "5", anchor=Target("term", "Results per page"))
        for children in (
            (row((0, 0), "description term", "Results per page"), row((0, 1), "description value", "5"),
             row((0, 2), "description value", "9")),
            (row((0, 0), "description term", "Results per page"), row((1, 0), "description value", "5")),
        ):
            with self.subTest(children=children):
                driver = Driver(row((0,), "description list"), row((1,), "description list"), *children)
                with self.assertRaises(JourneyFailure):
                    self.window(driver).observe(target)

        driver = Driver(row((0,), "description list"), row((0, 0), "description term", "Results per page"),
                        row((0, 1), "description value", "5"), row((0, 2), "description term", "Engagement"),
                        row((0, 3), "description value", "internship"))
        self.assertEqual(self.window(driver).observe(target), "5")

    def test_visible_static_reference_pairs_allow_only_the_complete_own_paragraph(self):
        expected = "Saved. Local reference abc"
        driver = Driver(row((0,), "paragraph", text="Saved. \ufffc"),
                        row((0, 0), "static", "Local reference abc"),
                        row((1,), "paragraph", text="Other. Local reference xyz"))
        self.assertEqual(self.window(driver).observe(Target("text", re.compile(re.escape(expected)))), expected)
        driver.rows.append(row((0, 1), "static", "Local reference other"))
        with self.assertRaises(JourneyFailure):
            self.window(driver).observe(Target("text", expected))

    def test_absence_requires_the_original_owner_and_refuses_visible_or_ambiguous_evidence(self):
        panel = Target("region", "Saved checks")
        target = Target("button", "Old reference", (panel,))
        driver = Driver(row((0,), "section", labelled_by="Saved checks", xml_roles="region"),
                        row((1,), "push button", "Old reference"))
        self.window(driver).assert_absent(target)
        driver.rows.append(row((0, 0), "push button", "Old reference", showing=False))
        with self.assertRaises(JourneyFailure):
            self.window(driver).assert_absent(target)
        driver.rows.clear()
        with self.assertRaises(JourneyFailure):
            self.window(driver).assert_absent(target)

    def test_text_and_checkbox_state_require_exact_current_control(self):
        driver = Driver(row((0,), "entry", "Role terms", text="old", focused=True, enabled=False))
        with self.assertRaises(JourneyFailure):
            self.window(driver).enter(Target("entry", "Role terms"), "new")
        self.assertEqual(driver.typed, [])
        driver.rows[0]["states"].update(("ENABLED", "SENSITIVE", "EDITABLE"))
        driver.after_text = lambda value: driver.rows[0].update(text=value)
        self.window(driver).enter(Target("entry", "Role terms"), "new")
        self.assertEqual(driver.typed, ["new"])

        driver = Driver(row((0,), "check box", "Keep", focused=True))
        driver.after_space = lambda: driver.rows[0]["states"].add("CHECKED")
        window = self.window(driver)
        window.toggle(Target("checkbox", "Keep"), True)
        window.toggle(Target("checkbox", "Keep"), True)
        self.assertEqual(driver.keys, ["space"])
        with self.assertRaises(JourneyFailure):
            window.toggle(Target("checkbox", "Keep"), False)
        self.assertEqual(driver.keys, ["space", "space"])

class TransitionEvidenceTests(unittest.TestCase):
    def test_only_passive_positive_observation_may_replace_a_transient_frame(self):
        from unittest.mock import patch
        from journey_protocol import NativeReadFailure

        target = Target("button", "Create a goal")
        for operation, allowed in (
            (lambda window: window.observe(target), True),
            (lambda window: window.observe(target, require_focus=True), False),
            (lambda window: window.assert_absent(target), False),
            (lambda window: window.activate(target), False),
        ):
            driver = Driver(row((0,), "button", "Create a goal", focused=True))
            valid = driver.snapshot()
            window = KeyboardWindow(driver, lambda: self.fail("unexpected confirmation"))
            with patch.object(driver, "snapshot", side_effect=[NativeReadFailure("native-change"), valid]) as observe:
                if allowed:
                    self.assertEqual(operation(window), "Create a goal")
                    self.assertEqual(observe.call_count, 2)
                else:
                    with self.assertRaisesRegex(JourneyFailure, "^native-change$"):
                        operation(window)
                    self.assertEqual(observe.call_count, 1)
            self.assertEqual(driver.keys, [])

    def test_confirmation_does_not_replace_a_frame_lost_during_the_original_terms_check(self):
        from unittest.mock import Mock, patch
        from installed_journey import _keep
        from journey_protocol import NativeReadFailure

        driver = Driver(
            row((0,), "button", "Search with Panta", focused=True),
            row((1,), "heading", "Review your Panta request"),
            row((2,), "paragraph", text="Synthetic search workshop · Panta"),
            row((3, 0), "term", text="Role terms"),
            row((3, 1), "definition", text="synthetic engineer"),
        )
        valid = driver.snapshot()
        arm = Mock()
        window = KeyboardWindow(driver, arm)
        with patch.object(driver, "snapshot", side_effect=[
            valid, valid, valid, NativeReadFailure("native-change"), valid,
        ]) as observe:
            with self.assertRaisesRegex(JourneyFailure, "^review-terms-native-change$"):
                _keep(window)
            self.assertEqual(observe.call_count, 4)
        arm.assert_not_called()
        self.assertEqual(driver.keys, [])

    def test_repeated_passive_changes_finish_at_the_original_deadline(self):
        from unittest.mock import patch
        from journey_protocol import NativeReadFailure

        driver = Driver(row((0,), "button", "Create a goal", focused=True))
        window = KeyboardWindow(driver, lambda: self.fail("unexpected confirmation"), observation_timeout=2)
        clock = [0]

        def advance(seconds):
            clock[0] += seconds

        with patch("keyboard_window.monotonic", side_effect=lambda: clock[0]), \
                patch("keyboard_window.sleep", side_effect=advance), patch("keyboard_window._POLL_INTERVAL", 1), \
                patch.object(driver, "snapshot", side_effect=NativeReadFailure("native-change")) as sample:
            with self.assertRaisesRegex(JourneyFailure, "^native-change$"):
                window.observe(Target("button", "Create a goal"))
        self.assertEqual(clock[0], 2)
        self.assertEqual(sample.call_count, 2)
        self.assertEqual(driver.keys, [])

    def test_missing_target_uses_only_the_time_left_before_another_observation(self):
        from unittest.mock import patch

        driver = Driver(row((0,), "button", "Other goal", focused=True))
        window = KeyboardWindow(driver, lambda: self.fail("unexpected confirmation"), observation_timeout=1.5)
        clock = [0.0]

        def advance(seconds):
            clock[0] += seconds

        with patch("keyboard_window.monotonic", side_effect=lambda: clock[0]), \
                patch("keyboard_window.sleep", side_effect=advance), patch("keyboard_window._POLL_INTERVAL", 1), \
                patch.object(driver, "snapshot", wraps=driver.snapshot) as sample:
            with self.assertRaises(JourneyFailure):
                window.observe(Target("button", "Create a goal"))
        self.assertEqual(clock[0], 1.5)
        self.assertEqual(sample.call_count, 2)
        self.assertEqual(driver.keys, [])

    def test_passive_read_never_accepts_a_late_complete_frame_or_retries_a_label_failure(self):
        from unittest.mock import patch
        from journey_protocol import NativeReadFailure

        driver = Driver(row((0,), "button", "Create a goal", focused=True))
        window = KeyboardWindow(driver, lambda: None)
        target = Target("button", "Create a goal")
        with patch("keyboard_window.monotonic", side_effect=[0, 6]), self.assertRaises(JourneyFailure):
            window.observe(target)
        with patch.object(driver, "snapshot", side_effect=NativeReadFailure("native-label")) as observe:
            with self.assertRaisesRegex(JourneyFailure, "^native-label$"):
                window.observe(target)
        observe.assert_called_once()
        self.assertEqual(driver.keys, [])

    def test_task_specific_native_failure_respects_the_opposite_entry_phase(self):
        from journey_protocol import NativeReadFailure, accepts_diagnostic, checked_task

        def fail():
            raise NativeReadFailure("native-change")

        with self.assertRaisesRegex(JourneyFailure, "^agent-open-native-change$"):
            checked_task("agent-open", fail)
        self.assertTrue(accepts_diagnostic("forgotten", "agent-open-native-change", "opportunities"))
        self.assertTrue(accepts_diagnostic("acknowledged", "agent-open-native-change", "opportunities"))
        self.assertFalse(accepts_diagnostic("forgotten", "agent-open-native-change", "agent"))
        self.assertFalse(accepts_diagnostic("forgotten", "direct-panta-native-change", "opportunities"))
        self.assertFalse(accepts_diagnostic("finalize", "ready-native-change", "agent"))



class ForegroundTodayTests(unittest.TestCase):
    today = Target("heading", "Today")
    create = Target("button", "Create a goal")

    @staticmethod
    def desktop(*, document=True, leaf=None):
        return [
            row((), "frame", focused=True),
            row((0,), "panel", focused=True),
            row((0, 0), "document web", focused=document),
            row((0, 0, 0), "heading", "Today"),
            row((0, 0, 1), "button", "Today", focused=leaf == 1),
            row((0, 0, 2), "button", "Settings", focused=leaf == 2),
            row((0, 0, 3), "button", "Create a goal", focused=leaf == 3),
        ]

    def window(self, driver, **limits):
        window = KeyboardWindow(driver, lambda: self.fail("first poll"), **limits)
        window.observe(self.today)
        return window

    def test_one_document_tab_then_real_today_focus_order(self):
        driver = Driver(*self.desktop(), complete=False)
        window = self.window(driver)
        driver.after_tab = lambda: setattr(driver, "rows", self.desktop(leaf=len(driver.keys)))
        window.activate(self.create, first_today=True)
        self.assertEqual(driver.keys, ["Tab", "Tab", "Tab", "Return"])

    def test_unfocused_document_requires_actual_two_stage_keyboard_custody(self):
        for frame_has_focus in (True, False):
            with self.subTest(frame_has_focus=frame_has_focus):
                rows = self.desktop(document=False)
                rows[0]["states"].add("ACTIVE")
                if not frame_has_focus:
                    for ancestor in rows[:2]:
                        ancestor["states"].discard("FOCUSED")
                driver = Driver(*rows, complete=False)
                checks = []
                driver.keyboard_owner = lambda: checks.append("window") or True

                def dispatch(before_input):
                    checks.append("dispatch")
                    before_input()
                    driver.key("Tab")

                driver.keyboard_entry_tab = dispatch
                window = self.window(driver)
                driver.after_tab = lambda: setattr(driver, "rows", self.desktop(leaf=len(driver.keys)))
                window.activate(self.create, first_today=True)
                self.assertEqual(checks, ["window", "dispatch"])
                self.assertEqual(driver.keys, ["Tab", "Tab", "Tab", "Return"])

    def test_alternative_rechecks_original_snapshot_and_refuses_a_second_document(self):
        for fault in ("replaced", "hidden-document", "hidden-container", "wrong-owner", "lost-dispatch",
                      "inactive-frame", "lost-active-frame"):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(document=False), complete=False)
                if fault != "inactive-frame":
                    driver.rows[0]["states"].add("ACTIVE")
                window = self.window(driver)
                if fault == "hidden-document":
                    driver.rows.append(row((1,), "document web", visible=False))
                if fault == "hidden-container":
                    driver.rows[1]["states"].discard("VISIBLE")

                def authorize():
                    if fault == "replaced":
                        driver.rows[2]["identity"] = "replacement"
                    if fault == "lost-active-frame":
                        driver.rows[0]["states"].discard("ACTIVE")
                    return fault != "wrong-owner"

                driver.keyboard_owner = authorize

                dispatches = []

                def dispatch(before_input):
                    dispatches.append(True)
                    self.assertEqual(fault, "lost-dispatch")
                    before_input()
                    raise JourneyFailure("native-owner")

                driver.keyboard_entry_tab = dispatch
                with self.assertRaises(JourneyFailure):
                    window.activate(self.create, first_today=True)
                self.assertEqual(driver.keys, [])
                self.assertEqual(dispatches, [True] if fault == "lost-dispatch" else [])

    def test_startup_owner_reports_first_closed_failure_without_an_extra_read(self):
        for fault, detail in (
            ("window", "root-window"), ("panel", "root-other"),
            ("hidden", "owner-hidden"), ("inactive", "root-inactive"),
            ("competing", "focus-competing"), ("multiple", "documents-multiple"),
            ("editable", "owner-editable"), ("heading", "heading-changed"),
            ("action", "action-owner"), ("second", "owner-changed"),
        ):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(document=False), complete=False)
                driver.rows[0]["states"].add("ACTIVE")
                reads = []
                real_snapshot = driver.snapshot
                driver.snapshot = lambda: reads.append(True) or real_snapshot()
                if fault in ("window", "panel"):
                    driver.rows[0]["role"] = fault
                if fault == "editable":
                    driver.rows[2]["states"].add("EDITABLE")
                window = self.window(driver)
                if fault == "hidden":
                    driver.rows[1]["states"].discard("VISIBLE")
                if fault == "inactive":
                    driver.rows[0]["states"].discard("ACTIVE")
                if fault == "competing":
                    driver.rows.append(row((1,), "panel", focused=True))
                if fault == "multiple":
                    driver.rows.append(row((1,), "document web", visible=False))
                if fault == "heading":
                    driver.rows[3]["identity"] = "new-heading"
                if fault == "action":
                    driver.rows[6]["identity"] = None

                def owner():
                    if fault == "second":
                        driver.rows[0]["states"].discard("FOCUSED")
                    return True

                driver.keyboard_owner = owner
                with self.assertRaises(JourneyFailure) as failure:
                    window.activate(self.create, first_today=True)
                self.assertEqual(failure.exception.detail, detail)
                self.assertEqual(len(reads), 3 if fault == "second" else 2)
                self.assertEqual(driver.keys, [])

    def test_invalid_initial_heading_owner_and_crossed_ancestry_stay_distinct(self):
        for fault, detail in (("duplicate-heading", "heading-owner"),
                              ("crossed", "owner-ancestry"), ("initial-binding", "owner-binding")):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(), complete=False)
                if fault == "initial-binding":
                    driver.rows[3]["identity"] = None
                if fault == "crossed":
                    driver.rows[6]["path"] = (9,)
                window = self.window(driver)
                if fault == "duplicate-heading":
                    driver.rows.append(row((0, 0, 8), "heading", "Today"))
                with self.assertRaises(JourneyFailure) as failure:
                    window.activate(self.create, first_today=True)
                self.assertEqual(failure.exception.detail, detail)
                self.assertEqual(driver.keys, [])

    def test_lost_heading_binding_at_final_recheck_earns_no_return(self):
        driver = Driver(*self.desktop(), complete=False)
        snapshots = []
        real_snapshot = driver.snapshot
        driver.snapshot = lambda: snapshots.append(True) or real_snapshot()
        window = self.window(driver)
        driver.after_tab = lambda: setattr(driver, "rows", self.desktop(leaf=len(driver.keys)))

        def lose_heading():
            driver.rows[3]["identity"] = None

        with self.assertRaises(JourneyFailure) as failure:
            window.activate(self.create, first_today=True, scope_guard=lose_heading)
        self.assertEqual(failure.exception.detail, "heading-changed")
        self.assertEqual(driver.keys, ["Tab", "Tab", "Tab"])
        self.assertEqual(len(snapshots), 6)

    def test_foreground_document_refusals_never_input(self):
        for fault in ("unfocused", "competing", "editable", "foreign", "substituted-owner", "duplicate"):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(), complete=False)
                window = self.window(driver)
                if fault == "unfocused":
                    driver.rows[2]["states"].remove("FOCUSED")
                elif fault == "competing":
                    driver.rows.append(row((1,), "document web"))
                elif fault == "editable":
                    driver.rows[2]["states"].add("EDITABLE")
                elif fault == "foreign":
                    driver.rows.append(row((1,), "panel", focused=True))
                elif fault == "duplicate":
                    driver.rows[2]["identity"] = driver.rows[3]["identity"]
                else:
                    driver.rows[1]["identity"] = "replacement"
                with self.assertRaises(JourneyFailure):
                    window.activate(self.create, first_today=True)
                self.assertEqual(driver.keys, [])

    def test_fresh_traversal_checks_never_replace_lost_focus_or_identity(self):
        for fault in ("lost", "target", "document", "frame", "repeat"):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(), complete=False)
                window = self.window(driver)

                def after_tab():
                    driver.rows = self.desktop(leaf=None if fault == "lost" else 1)
                    if fault in ("target", "document", "frame"):
                        position = {"target": 6, "document": 2, "frame": 0}[fault]
                        driver.rows[position]["identity"] = "replacement"

                driver.after_tab = after_tab
                with self.assertRaises(JourneyFailure):
                    window.activate(self.create, first_today=True)
                self.assertEqual(driver.keys, ["Tab", "Tab"] if fault == "repeat" else ["Tab"])

    def test_bootstrap_refuses_unqualified_intermediate_focus_after_one_tab(self):
        for fault in ("heading", "hidden", "disabled", "offscreen", "unrelated", "duplicate"):
            with self.subTest(fault=fault):
                driver = Driver(*self.desktop(), complete=False)
                window = self.window(driver)

                def after_tab():
                    driver.rows = self.desktop(leaf=min(len(driver.keys), 3))
                    if len(driver.keys) != 1:
                        return
                    focused = driver.rows[4]
                    if fault == "heading":
                        focused["role"] = "heading"
                    elif fault == "hidden":
                        focused["states"].remove("VISIBLE")
                    elif fault == "disabled":
                        focused["states"].remove("SENSITIVE")
                    elif fault == "offscreen":
                        focused["rect"] = (101, 10, 40, 20)
                    elif fault == "unrelated":
                        focused["name"] = "Browser inbox"
                    else:
                        driver.rows[5]["identity"] = focused["identity"]

                driver.after_tab = after_tab
                with self.assertRaises(JourneyFailure):
                    window.activate(self.create, first_today=True)
                self.assertEqual(driver.keys, ["Tab"])

    def test_ordinary_first_focus_spends_eligibility(self):
        driver = Driver(*self.desktop(leaf=3), complete=False)
        window = self.window(driver)
        window.activate(self.create, first_today=True)
        driver.rows = self.desktop()
        with self.assertRaises(JourneyFailure):
            window.activate(self.create, first_today=True)
        self.assertEqual(driver.keys, ["Return"])

    def test_zero_original_tab_budget_refuses_bootstrap(self):
        driver = Driver(*self.desktop(), complete=False)
        window = self.window(driver, tab_limit=0)
        with self.assertRaises(JourneyFailure):
            window.activate(self.create, first_today=True)
        self.assertEqual(driver.keys, [])

    def test_expired_first_reach_refuses_without_input(self):
        from unittest.mock import patch

        driver = Driver(*self.desktop(), complete=False)
        window = self.window(driver)
        with patch("keyboard_window.monotonic", side_effect=(0, 6)):
            with self.assertRaises(JourneyFailure):
                window.activate(self.create, first_today=True)
        self.assertEqual(driver.keys, [])

    def test_first_reach_diagnostics_are_cut_bound(self):
        from journey_protocol import accepts_diagnostic

        for origin in ("opportunities", "agent"):
            self.assertTrue(accepts_diagnostic("preview", "goal-old-start-document-absent", origin))
            self.assertFalse(accepts_diagnostic("kept", "goal-old-start-document-absent", origin))
            self.assertFalse(accepts_diagnostic("preview", "goal-open-document-absent", origin))
            self.assertFalse(accepts_diagnostic("preview", "goal-new-start-document-absent", origin))
            for phase in ("kept", "forgotten", "acknowledged"):
                self.assertTrue(accepts_diagnostic(phase, "goal-open-document-absent", origin))
        self.assertFalse(accepts_diagnostic("kept", "goal-open-document-absent", "other"))


if __name__ == "__main__":
    unittest.main()
