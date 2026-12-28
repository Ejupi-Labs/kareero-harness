"""Offline controls for the installed Today comparison."""

from contextlib import contextmanager
from pathlib import Path
import sys
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from installed_inbox_check import CheckFailure

# The pure observations use the original desktop module, without a desktop bus.
with patch.dict(sys.modules, {"pyatspi": ModuleType("pyatspi"),
                              "gi.repository": SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))}):
    import installed_desktop_window as desktop
    import today_journey as journey


VISIBLE = {"VISIBLE", "SHOWING"}
ACTION = VISIBLE | {"ENABLED", "SENSITIVE", "FOCUSABLE"}
STAMP = "2026-10-05T12:00:00Z"


def row(name, role, states=VISIBLE, **fields):
    return {"name": name, "text": "", "role": role, "states": states,
            "rect": (10, 10, 80, 20), **fields}


@patch.dict(sys.modules, {"installed_desktop_window": desktop})
class TodayControls(unittest.TestCase):
    def today(self, focused=True):
        return [
            row("Saved work", "heading", path=(0, 1, 0)),
            row("Browser inbox", "push button", ACTION | ({"FOCUSED"} if focused else set()),
                path=(0, 1, 1, 0), description=journey.INBOX_HELP,
                description_channels=("", journey.INBOX_HELP)),
            row(journey.INBOX_HELP, "paragraph", path=(0, 1, 1, 1)),
            row("Listings", "push button", ACTION, path=(0, 1, 2, 0),
                description=journey.MANUAL_HELP, description_channels=("", journey.MANUAL_HELP)),
            row(journey.MANUAL_HELP, "paragraph", path=(0, 1, 2, 1)),
            row("Today", "heading", path=(0, 0)),
        ]

    def test_inbox_requires_single_today_and_saved_work_headings(self):
        rows = self.today()
        self.assertIs(journey.today_inbox(rows), rows[1])
        for bad in (rows[:-1], rows + [rows[-1]], rows[1:], rows + [rows[0]],
                    rows[:1] + rows[2:], rows + [rows[1]], rows[:3] + rows[4:], rows[:2] + rows[3:]):
            with self.subTest(count=len(bad)):
                self.assertIsNone(journey.today_inbox(bad))

    def test_exact_help_can_arrive_once_or_in_both_channels(self):
        for index, expected in ((1, journey.INBOX_HELP), (3, journey.MANUAL_HELP)):
            for channels in ((expected, ""), ("", expected), (expected, expected),
                             ("", ""), (expected, "Extra"), ("Extra", expected),
                             (expected + " Extra", ""), (journey.MANUAL_HELP, journey.INBOX_HELP)):
                with self.subTest(index=index, channels=channels):
                    rows = self.today()
                    rows[index]["description_channels"] = channels
                    rows[index]["description"] = " ".join(filter(None, channels))
                    if expected in channels and all(value in ("", expected) for value in channels):
                        self.assertIs(journey.today_inbox(rows), rows[1])
                    else:
                        self.assertIsNone(journey.today_inbox(rows))

    def test_inbox_return_checks_real_focus_without_moving_it(self):
        window = Mock()
        rows = self.today()
        rows[1]["description"] = rows[2]["name"]
        window.wait.side_effect = lambda predicate, *_: rows if predicate(rows) else self.fail("unproven return")
        window.client.return_value = (0, 0, 960, 700)
        journey.return_to_inbox(window)
        window.key.assert_not_called()
        window.focus.assert_not_called()
        predicate = window.wait.call_args.args[0]
        rows[1]["states"] = ACTION
        self.assertFalse(predicate(rows))

    def test_replaced_focused_inbox_does_not_authorize_return(self):
        rows = self.today()
        rows[1]["description"] = rows[2]["name"]
        rows[1]["native_button"] = object()
        window = Mock()
        window.focus.return_value = dict(rows[1], native_button=object())
        window.snapshot.return_value = rows
        window.client.return_value = (0, 0, 960, 700)
        dispatched = []
        def key(name, reason, *, before_dispatch):
            before_dispatch()
            dispatched.append(name)
        window.key.side_effect = key
        with self.assertRaises(CheckFailure):
            journey.press(window, "Browser inbox", journey.BUTTONS, "today-inbox", journey.today_inbox)
        self.assertEqual(dispatched, [])

    def test_browser_and_manual_shelves_are_distinct_and_exact(self):
        browser = row("From your browser, 1 linked", "toggle button", ACTION)
        manual = row("Entered manually, No manually entered listings linked to this goal.", "toggle button", ACTION)
        rows = [row(journey.GOAL, "heading"), browser, manual]
        self.assertEqual(journey.goal_shelves(rows, earlier=True), (browser, manual))
        for bad in ([row(journey.OTHER_GOAL, "heading"), browser, manual],
                    rows + [manual], rows[:2], rows + [row(journey.OTHER_GOAL, "heading")]):
            self.assertIsNone(journey.goal_shelves(bad, earlier=True))
        empty = dict(browser, name="From your browser, No browser listings linked to this goal.")
        self.assertEqual(journey.goal_shelves([row(journey.OTHER_GOAL, "heading"), empty, manual],
                                              earlier=False), (empty, manual))


    def test_newer_goal_refuses_each_visible_fact_and_both_actions_anywhere(self):
        rows = [row(journey.OTHER_GOAL, "heading", path=(0, 0)),
                row("", "details", path=(0, 1)),
                row(journey.BROWSER_EMPTY, "toggle button", ACTION, path=(0, 1, 0)),
                row("", "details", path=(0, 2)),
                row(journey.MANUAL_EMPTY, "toggle button", ACTION, path=(0, 2, 0))]
        window = Mock()
        journey.later_goal_empty(window, STAMP)
        empty = window.wait.call_args_list[0].args[0]
        self.assertTrue(empty(rows))
        for value in (journey.TITLE, journey.EMPLOYER, journey.ADDRESS, journey.EXCERPT, journey.ODOO_SOURCE, STAMP,
                      journey.ASSESS, journey.PREPARE, journey.ASSESS + " for " + journey.TITLE,
                      journey.PREPARE + " for " + journey.TITLE):
            with self.subTest(value=value):
                stray = row(value, "push button" if value.startswith((journey.ASSESS, journey.PREPARE))
                            else "paragraph", path=(0, 3))
                self.assertFalse(empty([*rows, stray]))
                self.assertTrue(empty([*rows, dict(stray, states=set())]))
        self.assertTrue(empty([*rows, row("Another employer", "paragraph", path=(0, 3))]))

    def test_fourth_window_checks_manual_open_then_exact_original_evidence(self):
        local_faults = {
            "local-missing": "today-manual-shelf-guidance-missing",
            "local-duplicate": "today-manual-shelf-guidance-duplicate",
            "local-crossed": "today-manual-shelf-guidance-owner",
            "local-under-summary": "today-manual-shelf-guidance-owner",
            "local-summary-carrier": "today-manual-shelf-guidance-owner",
            "local-ambiguous-path": "today-manual-shelf-guidance-owner",
            "local-browser-body": "today-manual-shelf-browser-exposed",
            "local-early-listing": "today-manual-shelf-browser-early",
            "local-early-action": "today-manual-shelf-browser-early",
        }
        for fault in (None, "wrapped", "expandable", "mixed-closed-states",
                      "container-flags", "container-and-summary", "container-expansion", "unproved-container",
                      "hidden-container", "editable-container", "owner-swapped", "owner-aliased", "parent-conflict",
                      "extra-summary", "initially-expanded", "manual-missing", "unproved-owner-identity",
                      "missing-state", "contradictory-state", "closed-hidden", "closed-early-body",
                      "closed-early-listing", "closed-assess", "closed-excerpt", "manual-assess", "manual-stamp",
                      *(prefix + "defunct-" + owner for prefix in ("", "final-")
                        for owner in ("article", "assess", "prepare")),
                      "crossed-identities", "manual-replacement",
                      "browser-replaced-during-manual", "manual-no-expansion", "manual-crossed-guidance",
                      "browser-no-expansion", "browser-contradiction", "manual-replaced-during-browser",
                      "capture", "generic-container", "reused-owner", "manual-namesake", "duplicate-action", "manual-fact", "manual-action",
                      *(f"{kind}-{action}" for kind in ("missing", "duplicate", "hidden", "disabled",
                         "wrong-owner", "wrong-name", "duplicate-path", "final-loss",
                         "final-reparent", "final-replace")
                        for action in ("assess", "prepare")),
                      "local-positive", "caption-wrong", "caption-duplicate", "caption-unindexed",
                      "duplicate-fact", "extra-article", "missing-article", "changed-branch", "replaced-while-reading",
                      "changed-focused-summary", "unproved-ancestry", "deep-wrapper",
                      "interactive-wrapper", "crossed-wrapper", "duplicate-wrapper-path", "under-summary",
                      *local_faults, "local-nested", "local-guidance-lost-after-browser"):
            with self.subTest(fault=fault):
                name = (f"{journey.PREPARE} for {journey.TITLE}, from your browser, "
                        f"{journey.EMPLOYER} · Oct 5, 2026 12:00 UTC")
                assess_name = (f"Assess for this goal for {journey.TITLE}, from your browser, "
                               f"{journey.EMPLOYER} · Oct 5, 2026 12:00 UTC")
                browser = row(journey.ODOO_GROUP, "push button", ACTION | {"COLLAPSED"},
                              native_button=object(), path=(0, 1, 0))
                manual = row(journey.MANUAL_EMPTY, "toggle button", ACTION | {"COLLAPSED"},
                             native_button=object(), path=(0, 2, 0))
                rows = [row(journey.GOAL, "heading", path=(0, 0)),
                        row("", "details", set(VISIBLE), path=(0, 1), native_owner=object(), details=True), browser,
                        row("", "details", set(VISIBLE), path=(0, 2), native_owner=object(), details=True), manual]
                browser_parent, manual_parent = rows[1], rows[3]
                if fault in ("container-flags", "container-and-summary", "unproved-container"):
                    browser["states"] = set(ACTION)
                    browser_parent["states"].add("COLLAPSED")
                    if fault == "container-flags":
                        manual["states"] = set(ACTION)
                        manual_parent["states"].add("EXPANDABLE")
                    if fault == "unproved-container":
                        browser_parent.update(role="panel", details=False)
                if fault == "hidden-container":
                    manual_parent["states"].discard("VISIBLE")
                if fault == "editable-container":
                    browser_parent["states"].add("EDITABLE")
                if fault == "owner-aliased":
                    manual_parent["native_owner"] = browser_parent["native_owner"]
                if fault == "unproved-owner-identity":
                    browser_parent.pop("native_owner")
                if fault == "extra-summary":
                    rows.append(row("Another choice", "push button", set(ACTION), path=(0, 1, 2),
                                    native_button=object(), summary=True))
                if fault == "parent-conflict":
                    browser_parent["states"].add("EXPANDED")
                if fault == "initially-expanded":
                    browser["states"] = ACTION | {"EXPANDED"}
                if fault == "manual-missing":
                    manual["states"] = set(ACTION)
                if fault == "container-expansion":
                    manual["states"] = ACTION | {"EXPANDABLE"}
                if fault in ("expandable", "mixed-closed-states"):
                    browser["states"] = ACTION | {"EXPANDABLE"}
                    if fault == "expandable":
                        manual["states"] = ACTION | {"EXPANDABLE"}
                if fault == "missing-state":
                    browser["states"] = set(ACTION)
                if fault == "contradictory-state":
                    browser["states"].add("EXPANDED")
                if fault == "closed-hidden":
                    browser["states"].discard("VISIBLE")
                if fault == "crossed-identities":
                    manual["native_button"] = browser["native_button"]
                if fault == "closed-early-body":
                    rows.append(row("Premature saved rows", "section", path=(0, 1, 1)))
                if fault == "closed-early-listing":
                    rows.append(row(journey.TITLE, "heading", path=(0, 3)))
                if fault == "closed-assess":
                    rows.append(row(assess_name, "push button", ACTION, path=(0, 3)))
                if fault == "closed-excerpt":
                    rows.append(row(journey.EXCERPT, "paragraph", path=(0, 3)))
                dispatched = []
                window = Mock()
                window.client.return_value = (0, 0, 960, 700)
                window.snapshot.return_value = rows

                def wait(predicate, reason):
                    if not predicate(rows):
                        raise CheckFailure(reason)
                    return rows

                def focus(name, *_):
                    for candidate in (browser, manual):
                        candidate["states"].discard("FOCUSED")
                    selected = next(candidate for candidate in (browser, manual) if candidate["name"] == name)
                    selected["states"].add("FOCUSED")
                    if selected is browser and fault == "changed-focused-summary":
                        return dict(selected, path=(0, 3, 0))
                    return selected

                def key(key_name, reason, *, before_dispatch):
                    before_dispatch()
                    self.assertEqual(key_name, "Return")
                    selected = next(candidate for candidate in (browser, manual) if "FOCUSED" in candidate["states"])
                    dispatched.append(selected["name"])
                    selected["states"].discard("COLLAPSED")
                    if not (selected is manual and fault == "manual-no-expansion"
                            or selected is browser and fault == "browser-no-expansion"):
                        selected["states"].add("EXPANDED")
                    if fault in ("container-flags", "container-and-summary", "container-expansion"):
                        parent = manual_parent if selected is manual else browser_parent
                        parent["states"].discard("COLLAPSED")
                        if fault == "container-flags" or (selected is manual and fault == "container-expansion"):
                            selected["states"].discard("EXPANDED")
                            parent["states"].add("EXPANDED")
                    if selected is manual and fault == "owner-swapped":
                        browser_parent["native_owner"] = object()
                    if selected is browser and fault == "browser-contradiction":
                        selected["states"].add("COLLAPSED")
                    if selected is manual:
                        if fault == "manual-replacement":
                            manual["native_button"] = object()
                        if fault == "browser-replaced-during-manual":
                            browser["native_button"] = object()
                        path = (0, 1, 1) if fault == "manual-crossed-guidance" else (0, 2, 1)
                        if fault == "local-summary-carrier":
                            manual["text"] = journey.MANUAL_BODY
                        elif fault == "local-missing":
                            rows.append(row(journey.MANUAL_BODY + " Additional text.", "paragraph", path=path))
                        elif fault in ("local-nested", "local-ambiguous-path", "local-guidance-lost-after-browser"):
                            rows.append(row("", "section", path=(0, 2, 1)))
                            if fault == "local-ambiguous-path":
                                rows.append(row("", "panel", path=(0, 2, 1)))
                            rows.append(row("", "paragraph", path=(0, 2, 1, 0), text=journey.MANUAL_BODY))
                            rows.append(row(journey.MANUAL_BODY, "paragraph", states=set(), path=(0, 2, 1, 1)))
                        else:
                            path = {"local-crossed": (0, 1, 1), "local-under-summary": (0, 2, 0, 1)}.get(fault, path)
                            rows.append(row(journey.MANUAL_BODY, "paragraph", path=path))
                            if fault == "local-duplicate":
                                rows.append(row("", "text", path=(0, 2, 2), text=journey.MANUAL_BODY))
                        if fault in ("local-missing", "local-duplicate", "local-browser-body"):
                            rows.append(row("Premature saved rows", "section", path=(0, 1, 2)))
                        if fault in ("local-browser-body", "local-early-listing"):
                            rows.append(row(journey.TITLE, "heading", path=(0, 3)))
                        if fault == "manual-assess":
                            rows.append(row(assess_name, "push button", ACTION, path=(0, 3)))
                        if fault == "manual-stamp":
                            rows.append(row("", "paragraph", path=(0, 3), text=STAMP))
                        if fault == "local-early-action":
                            rows.append(row(name, "push button", ACTION, path=(0, 3)))
                    else:
                        if fault == "local-guidance-lost-after-browser":
                            rows[:] = [item for item in rows if item["text"] != journey.MANUAL_BODY]
                        if fault == "manual-replaced-during-browser":
                            manual["native_button"] = object()
                        article = (0, 1, 1)
                        if fault in ("wrapped", "deep-wrapper", "interactive-wrapper",
                                     "crossed-wrapper", "duplicate-wrapper-path", "under-summary"):
                            wrapper = {"crossed-wrapper": (0, 2, 2), "under-summary": (0, 1, 0)}.get(
                                fault, (0, 1, 1))
                            if fault != "under-summary":
                                role = "push button" if fault == "interactive-wrapper" else "section"
                                states = ACTION if fault == "interactive-wrapper" else VISIBLE
                                rows.append(row("", role, states, path=wrapper))
                            if fault == "duplicate-wrapper-path":
                                rows.append(row("", "section", path=wrapper))
                            if fault == "deep-wrapper":
                                wrapper = (*wrapper, 0)
                                rows.append(row("", "section", path=wrapper))
                            article = (*wrapper, 0)
                        if fault != "missing-article":
                            rows.append(row("", "article", path=article, native_article=object()))
                        rows.append(row(journey.TITLE, "heading", path=(*article, 0)))
                        action = (0, 2, 2) if fault == "manual-action" else (*article, 1)
                        rows.append(row(name, "push button", set(ACTION), path=action, native_owner=object()))
                        rows.append(row(assess_name, "push button", set(ACTION), path=(*article, 2), native_owner=object()))
                        if "defunct-" in (fault or ""):
                            target = {"article": rows[-4], "assess": rows[-1], "prepare": rows[-2]}[fault.split("-")[-1]]
                            def retire(*args, target=target, **kwargs):
                                target["states"] = target["states"] | {"DEFUNCT"}
                            if fault.startswith("final-"):
                                window.observe.side_effect = retire
                            else:
                                retire()
                        if fault == "generic-container":
                            rows[-4]["role"] = "section"
                        if fault == "reused-owner":
                            rows[-1]["native_owner"] = rows[-2]["native_owner"]
                        if fault == "manual-namesake":
                            rows[-3]["path"] = (0, 2, 5)
                        caption = name.split(", from your browser, ", 1)[1]
                        caption_fields = {} if fault == "caption-unindexed" else {"path": (*article, 11)}
                        rows.append(row(caption + (" extra" if fault == "caption-wrong" else ""),
                                        "paragraph", **caption_fields))
                        if fault == "caption-duplicate":
                            rows.append(row(caption, "paragraph", path=(*article, 12)))
                        for action_kind, action_name in (("assess", assess_name), ("prepare", name)):
                            target = next(item for item in rows if item["name"] == action_name)
                            if fault == "missing-" + action_kind:
                                rows.remove(target)
                            elif fault == "duplicate-" + action_kind:
                                rows.append(row(action_name, "push button", set(ACTION), path=(*article, 10)))
                            elif fault == "hidden-" + action_kind:
                                target["states"].discard("VISIBLE")
                            elif fault == "disabled-" + action_kind:
                                target["states"].discard("ENABLED")
                            elif fault == "wrong-owner-" + action_kind:
                                target["path"] = (0, 2, 4)
                            elif fault == "wrong-name-" + action_kind:
                                target["name"] += " extra"
                            elif fault == "duplicate-path-" + action_kind:
                                rows.append(row("Unrelated", "paragraph", path=target["path"]))
                        for index, value in enumerate((
                            journey.EMPLOYER, journey.ADDRESS, journey.EXCERPT, journey.ODOO_SOURCE,
                            STAMP if fault != "capture" else "2026-10-05T12:01:00Z",
                        ), 3):
                            path = (0, 2, 3) if fault == "manual-fact" and index == 3 else (*article, index)
                            fields = {} if fault == "unproved-ancestry" and index == 3 else {"path": path}
                            rows.append(row(value, "paragraph", **fields))
                        if fault == "duplicate-action":
                            rows.append(row(name, "push button", ACTION, path=(*article, 8)))
                        if fault == "duplicate-fact":
                            rows.append(row(journey.EMPLOYER, "paragraph", path=(*article, 9)))
                        if fault == "extra-article":
                            rows.append(row("", "article", path=(0, 1, 2)))
                        if fault == "changed-branch":
                            browser["path"] = (0, 2, 3)

                window.wait.side_effect = wait
                window.focus.side_effect = focus
                window.key.side_effect = key
                if (fault or "").startswith(("final-loss-", "final-reparent-", "final-replace-")):
                    def lose_action(*args, **kwargs):
                        target = assess_name if fault.endswith("-assess") else name
                        selected_action = next(item for item in rows if item["name"] == target)
                        if fault.startswith("final-loss-"):
                            rows.remove(selected_action)
                        elif fault.startswith("final-reparent-"):
                            selected_action["path"] = (*selected_action["path"][:-1], 13)
                        else:
                            selected_action["native_owner"] = object()
                    window.observe.side_effect = lose_action
                if fault == "replaced-while-reading":
                    def replace_article(*args, **kwargs):
                        original, = [item for item in rows if item["role"] == "article"]
                        original["native_article"] = object()

                    window.observe.side_effect = replace_article
                expected = (2, None)
                options = {"local_diagnostics": True} if ((fault or "").startswith(("local-", "caption-"))
                    or any((fault or "").endswith("-" + action) for action in ("assess", "prepare"))) else {}
                if "defunct-" in (fault or "") or fault in ("closed-assess", "manual-assess"):
                    options = {}
                if fault in (None, "wrapped", "expandable", "mixed-closed-states",
                             "container-flags", "container-and-summary", "container-expansion", "local-nested", "local-positive"):
                    journey.reopen_original_listing(window, STAMP, **options)
                    window.observe.assert_called_once()
                else:
                    with self.assertRaises(CheckFailure) as raised:
                        journey.reopen_original_listing(window, STAMP, **options)
                    expected = {
                        **{name: (1, reason) for name, reason in local_faults.items()},
                        "missing-state": (0, "today-saved-shelves-browser-missing"),
                        "manual-missing": (0, "today-saved-shelves-manual-missing"),
                        "unproved-container": (0, "today-saved-shelves-browser-missing"),
                        "initially-expanded": (0, "today-saved-shelves-browser-open"),
                        "contradictory-state": (0, "today-saved-shelves-browser-conflict"),
                        "parent-conflict": (0, "today-saved-shelves-browser-conflict"),
                        "owner-swapped": (1, "today-manual-shelf-owner"),
                        "owner-aliased": (0, "today-saved-shelves-owner"),
                        "unproved-owner-identity": (0, "today-saved-shelves-owner"),
                        "hidden-container": (0, "today-saved-shelves-owner"),
                        "editable-container": (0, "today-saved-shelves-owner"),
                        "extra-summary": (0, "today-saved-shelves-owner"),
                        "closed-hidden": (0, "today-saved-shelves-browser-summary"),
                        "closed-early-body": (0, "today-saved-shelves-early-content"),
                        "closed-early-listing": (0, "today-saved-shelves-early-content"),
                        "closed-assess": (0, "today-saved-shelves-early-content"),
                        "closed-excerpt": (0, "today-saved-shelves-early-content"),
                        "manual-assess": (1, "today-manual-shelf-guidance"),
                        "manual-stamp": (1, "today-manual-shelf-guidance"),
                        "crossed-identities": (0, "today-saved-shelves-owner"),
                        "manual-replacement": (1, "today-manual-shelf-owner"),
                        "browser-replaced-during-manual": (1, "today-manual-shelf-owner"),
                        "manual-no-expansion": (1, "today-manual-shelf-state"),
                        "manual-crossed-guidance": (1, "today-manual-shelf-guidance"),
                        "changed-focused-summary": (1, "today-browser-shelf"),
                        "browser-no-expansion": (2, "today-linked-evidence-state"),
                        "browser-contradiction": (2, "today-linked-evidence-state"),
                        "manual-replaced-during-browser": (2, "today-linked-evidence-owner"),
                        "changed-branch": (2, "today-linked-evidence-owner"),
                        "replaced-while-reading": (2, "today-linked-evidence-owner"),
                        **{f"final-{kind}-{action}": (2, "today-linked-evidence-owner")
                           for kind in ("reparent", "replace") for action in ("assess", "prepare")},
                    }.get(fault, (2, "today-linked-evidence"))
                    self.assertEqual(raised.exception.reason, expected[1])
                    if fault == "replaced-while-reading" or (fault or "").startswith("final-"):
                        window.observe.assert_called_once()
                    else:
                        window.observe.assert_not_called()
                self.assertEqual(dispatched, [journey.MANUAL_EMPTY, journey.ODOO_GROUP][:expected[0]])


class FourVisitControls(unittest.TestCase):
    def test_cleanup_refusal_preserves_first_failure_with_fixed_flag(self):
        @contextmanager
        def manager():
            try:
                yield
            finally:
                raise CheckFailure("firefox-fixture-cleanup")

        receipt = {}
        with self.assertRaises(CheckFailure) as raised:
            with journey.preserve_failure(manager(), receipt, "fixture"):
                raise CheckFailure("today-inbox")
        self.assertEqual(raised.exception.reason, "today-inbox")
        self.assertEqual(receipt, {"cleanupIncomplete": True, "cleanupOwners": ["fixture"]})

    def test_standalone_cleanup_refusal_is_marked_for_each_original_owner(self):
        for owner, reason in (("browser", "firefox-retirement"), ("fixture", "firefox-fixture-cleanup"),
                              ("pairing", "firefox-pairing-cleanup")):
            with self.subTest(reason=reason):
                @contextmanager
                def manager():
                    yield
                    raise CheckFailure(reason)

                browser = Mock()
                browser.retire.side_effect = CheckFailure(reason)
                custody = journey.retire_browser(browser) if reason == "firefox-retirement" else manager()
                receipt = {}
                with self.assertRaises(CheckFailure) as raised:
                    with journey.preserve_failure(custody, receipt, owner):
                        pass
                self.assertEqual(raised.exception.reason, reason)
                self.assertEqual(receipt, {"cleanupIncomplete": True, "cleanupOwners": [owner]})

    def test_multiple_retirement_failures_keep_the_first_observation(self):
        @contextmanager
        def manager(reason):
            try:
                yield
            finally:
                raise CheckFailure(reason)

        receipt = {"cleanupIncomplete": False, "cleanupOwners": []}
        with self.assertRaises(CheckFailure) as raised:
            with journey.preserve_failure(manager("firefox-fixture-cleanup"), receipt, "fixture"):
                with journey.preserve_failure(manager("firefox-retirement"), receipt, "browser"):
                    raise CheckFailure("today-saved-shelves")
        self.assertEqual(raised.exception.reason, "today-saved-shelves")
        self.assertEqual(receipt, {"cleanupIncomplete": True, "cleanupOwners": ["browser", "fixture"]})

    def test_setup_or_body_refusal_without_cleanup_failure_has_no_flag(self):
        for timing in ("setup", "body"):
            with self.subTest(timing=timing):
                @contextmanager
                def manager():
                    if timing == "setup":
                        raise CheckFailure("native-pairing")
                    yield

                receipt = {}
                with self.assertRaises(CheckFailure):
                    with journey.preserve_failure(manager(), receipt, "fixture"):
                        raise CheckFailure("today-inbox")
                self.assertEqual(receipt, {})

    def test_closed_record_ownership_and_no_newer_shortcut(self):
        calls = []
        windows = [Mock() for _ in range(4)]
        desktop = Mock(past_processes=[])
        record = SimpleNamespace(records_sha256="a" * 64)

        @contextmanager
        def launch():
            window = windows[len(desktop.past_processes)]
            window.viewport = {"width": 960, "height": 700}
            yield window
            desktop.past_processes.append(len(desktop.past_processes) + 1)

        @contextmanager
        def lifecycle(*_):
            yield

        def verify(workspace, goals=None, stamp=None, *, linked=False, expected=None):
            calls.append((len(desktop.past_processes), goals, stamp, linked, expected))
            return ("original goals", record if stamp else None)

        desktop.launch.side_effect = launch
        firefox = Mock()
        firefox.send_once.return_value = STAMP
        firefox.observations = []
        firefox.dismiss_receipt.side_effect = lambda: firefox.observations.extend(journey.FIREFOX_STEPS[:-1])
        firefox.close.side_effect = lambda: firefox.observations.append(journey.FIREFOX_STEPS[-1])
        receipt = {"observations": [], "viewports": [], "package": {"receiverSha256": "b" * 64}}

        helpers = {
            "FirefoxSession": Mock(return_value=firefox), "paired": lifecycle, "fixture": lifecycle,
            "verify_closed": verify, "create_goal": Mock(), "return_to_desktop": Mock(),
            "waiting_item": Mock(), "return_to_inbox": Mock(), "confirm_earlier_goal": Mock(),
            "later_goal_empty": Mock(), "earlier_goal": Mock(), "reopen_original_listing": Mock(),
        }
        with patch.multiple(journey, **helpers):
            journey.prove_firefox(desktop, Path("stage"), Path("firefox"), Path("home"),
                                  Path("workspace"), receipt)
        self.assertEqual(calls, [
            (1, None, None, False, None),
            (2, "original goals", STAMP, False, None),
            (3, "original goals", STAMP, True, record),
            (4, "original goals", STAMP, True, record),
        ])
        self.assertEqual(receipt["observations"], list(journey.STEPS))
        self.assertEqual(receipt["recordsSha256"], record.records_sha256)
        self.assertEqual(helpers["waiting_item"].call_args_list[0].args, (windows[1], STAMP))
        self.assertEqual(helpers["waiting_item"].call_args_list[1].args, (windows[2], STAMP))
        helpers["return_to_inbox"].assert_called_once_with(windows[1])
        helpers["confirm_earlier_goal"].assert_called_once_with(windows[2])
        helpers["later_goal_empty"].assert_called_once_with(windows[3], STAMP)
        helpers["reopen_original_listing"].assert_called_once_with(windows[3], STAMP)
        firefox.send_once.assert_called_once_with()
        firefox.retire.assert_called_once_with()
        for window in windows:
            window.close.assert_called_once_with()
        windows[2].key.assert_not_called()


if __name__ == "__main__":
    unittest.main()
