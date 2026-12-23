"""Synthetic refusal controls for the native Firefox UI observer."""

import importlib.util
from pathlib import Path
import sys
import types
import unittest
from unittest.mock import Mock, patch

from installed_inbox_check import CheckFailure, require


def load_popup():
    # The pure checks run where no AT-SPI session or X server is present.
    driver = types.ModuleType("installed_desktop_window")
    driver.BUTTONS = ("push button", "button")
    for name in ("belongs", "descendants_gone", "force_group", "get_text", "group_gone",
                 "input_command", "normalize", "owned_descendants", "process_start"):
        setattr(driver, name, Mock())
    driver.ACCESS_ERRORS = (RuntimeError, ValueError, OSError)

    def in_view(row, viewport):
        x, y, width, height = row["rect"]
        left, top, window_width, window_height = viewport
        return ({"SHOWING", "VISIBLE"} <= row["states"] and width > 0 and height > 0
                and x >= left and y >= top and x + width <= left + window_width
                and y + height <= top + window_height)

    driver.in_view = in_view
    with patch.dict(sys.modules, {"pyatspi": types.ModuleType("pyatspi"), "installed_desktop_window": driver}):
        spec = importlib.util.spec_from_file_location("installed_firefox_popup",
            Path(__file__).with_name("installed_firefox_popup.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


firefox = load_popup()
VIEW = (0, 0, 400, 600)
POPUP = (("frame", "Mozilla Firefox"), ("document web", firefox.POPUP))
NOTIFICATION = (("frame", "Mozilla Firefox"), ("notification", ""))
STAMP = "2026-04-20T08:31:45.123Z"
DESTINATION = "To Browser inbox on this device. No application will be sent."


def row(name, role="paragraph", *, text="", description="", ancestors=POPUP, visible=True,
        focused=False, rect=(10, 10, 100, 25)):
    states = {"VISIBLE", "ENABLED", "SENSITIVE"}
    if visible:
        states.add("SHOWING")
    if focused:
        states.update(("FOCUSED", "FOCUSABLE"))
    return {"name": name, "role": role, "text": text, "description": description,
            "states": states, "rect": rect, "ancestors": ancestors}


def preview(stamp=STAMP):
    return [row(firefox.TITLE, "heading"), row("", text=firefox.EMPLOYER),
            row(firefox.SOURCE, "description value"), row(firefox.URL, "description value"),
            row(stamp + " (UTC)", "description value"), row("", text=firefox.EXCERPT)]


def prompt():
    return [row(name, role, ancestors=NOTIFICATION) for name, role in (
        (firefox.ADDON + " requests additional settings", "label"),
        ("New permissions:", "heading"), ("New data collection:", "heading"),
        ("• Exchange messages with programs other than Firefox", "list item"),
        ("• The developer says the extension wants to collect: browsing activity, website content", "list item"),
        ("Deny", "button"), ("Allow", "button"),
    )]


def decision():
    paragraph = row("", text="To \ufffc on this device. \ufffc", rect=(10, 100, 350, 50))
    parents = (*POPUP, ("paragraph", ""))
    return [row("Send to Kareero", "button", focused=True, description=DESTINATION, rect=(10, 200, 350, 44)),
            row("Local delivery is allowed.", rect=(10, 160, 350, 25)), paragraph,
            row("", "static", ancestors=parents, text="Browser inbox", rect=(30, 104, 100, 20)),
            row("No application will be sent.", "section", ancestors=parents, rect=(10, 128, 350, 20))]


class FirefoxPopupControls(unittest.TestCase):
    def failure(self, reason):
        return self.assertRaisesRegex(CheckFailure, "^" + reason + "$")

    def test_require_the_exact_synthetic_fields_and_full_visible_time(self):
        expected = {"title", "employer", "source", "url", "excerpt"}
        self.assertEqual(firefox.listing_fields(preview(), VIEW), (expected, {STAMP}))
        rows = preview()
        rows[-1]["rect"] = (10, 590, 100, 25)
        self.assertEqual(firefox.listing_fields(rows, VIEW), (expected - {"excerpt"}, {STAMP}))
        rows = preview()
        rows[-2]["states"].discard("SHOWING")
        self.assertEqual(firefox.listing_fields(rows, VIEW), (expected, set()))
        for field in ("Odoo Recruitment · Job 2", firefox.URL + "-other", "2026-02-31T08:31:45.123Z (UTC)"):
            with self.failure("firefox-listing-mismatch"):
                firefox.listing_fields([row(field, "description value")], VIEW)
        with self.failure("firefox-listing-mismatch"):
            firefox.listing_fields(preview() + [row("2026-04-20T08:31:46.123Z (UTC)", "description value")], VIEW)

    def test_browser_page_is_not_a_popup_and_duplicate_popup_is_refused(self):
        fixture = (("frame", "Mozilla Firefox"), ("document web", firefox.TITLE))
        root = row(firefox.POPUP, "document web", ancestors=(("frame", "Mozilla Firefox"),))
        content = preview()
        page_text = row(firefox.EXCERPT, ancestors=fixture)
        self.assertEqual(firefox.popup([root, page_text, *content]), (root, content))
        self.assertEqual(firefox.popup([page_text]), (None, []))
        with self.failure("firefox-accessibility"):
            firefox.popup([root, dict(root)])

    def test_grant_requires_the_native_prompt_with_all_permissions_and_both_choices(self):
        choices = prompt()
        self.assertEqual(firefox.grant_prompt(choices, VIEW), choices[-1])
        self.assertIsNone(firefox.grant_prompt([dict(item, ancestors=POPUP) for item in choices], VIEW))
        for index in (1, 2, 3, 4, 5):
            with self.failure("firefox-permission-prompt"):
                firefox.grant_prompt(choices[:index] + choices[index + 1:], VIEW)
        with self.failure("firefox-permission-prompt"):
            firefox.grant_prompt(choices + [choices[-1]], VIEW)
        self.assertIsNone(firefox.grant_prompt([*choices[:-1], dict(choices[-1], rect=(10, 600, 100, 25))], VIEW))

    def test_delivery_requires_one_exact_visible_receipt_and_settled_focus(self):
        result = row("Delivery result", "panel", description=firefox.RECEIPT)
        check = row("Check review status", "button", focused=True)
        self.assertTrue(firefox.confirmed([result, check], VIEW))
        for description in ("Couldn’t confirm this send. Check Kareero before trying again.",
                            "This send reached Kareero on this device.",
                            firefox.RECEIPT + " Open Browser inbox in Kareero."):
            self.assertFalse(firefox.confirmed([dict(result, description=description), check], VIEW))
        self.assertFalse(firefox.confirmed([dict(result, rect=(0, 600, 100, 25)), check], VIEW))
        self.assertFalse(firefox.confirmed([result, dict(check, states={"SHOWING", "VISIBLE"})], VIEW))
        self.assertFalse(firefox.confirmed([result, check, row("Retry send", "button")], VIEW))
        self.assertFalse(firefox.confirmed([result, check, row("Previous send", "heading")], VIEW))
        with self.failure("firefox-unconfirmed-send"):
            firefox.confirmed([result, result, check], VIEW)

    def send_session(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observations.extend(firefox.FIREFOX_STEPS[:2])
        session.navigate_fixture = Mock(side_effect=lambda: session.mark("firefox-fixture-opened"))
        session.open_popup = Mock()
        session.read = Mock(return_value=STAMP)

        def grant(stamp):
            session.mark("firefox-native-grant-observed")
            session.permission_return = "retained"
            return stamp

        session.grant = Mock(side_effect=grant)
        session.focus = Mock()
        session.key = Mock()
        session.snapshot = Mock(return_value=[])
        root = row(firefox.POPUP, "document web", rect=VIEW)
        session.popup_rows = Mock(return_value=(root, decision()))
        return session

    def grant_session(self, returned):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observations.extend(firefox.FIREFOX_STEPS[:5])
        root = row(firefox.POPUP, "document web", rect=VIEW)
        original = [row("Allow local delivery", "button"), *preview()]
        session.snapshot = Mock(side_effect=[original, returned] + [returned] * 30)
        session.popup_rows = Mock(side_effect=lambda rows: (root, rows))
        session.focus, session.key, session.click = Mock(), Mock(), Mock()
        session.wait = Mock(return_value=prompt()[-1])
        session.review = Mock(return_value=STAMP)
        session.read = Mock(return_value="2026-04-20T08:31:47.123Z")
        return session

    def test_retained_grant_requires_the_decision_before_rescrolling(self):
        session = self.grant_session([*preview(), *decision()])
        self.assertEqual(session.grant(STAMP), STAMP)
        self.assertEqual(session.permission_return, "retained")
        session.review.assert_called_once_with()
        session.read.assert_not_called()
        for index in (0, 2, 3, 4):
            returned = decision()
            returned[index]["rect"] = (10, 590, 100, 25)
            session = self.grant_session([*preview(), *returned])
            with patch.object(firefox.time, "monotonic", side_effect=[0, 0, 17]), \
                 patch.object(firefox.time, "sleep"):
                with self.failure("firefox-destination"):
                    session.grant(STAMP)
            session.review.assert_not_called()
            session.read.assert_not_called()
            self.assertIsNone(session.permission_return)

    def test_recreated_unread_popup_requires_one_explicit_fresh_read(self):
        unread = [row("Read this listing", "button"), row("Local delivery is allowed.")]
        session = self.grant_session(unread)
        self.assertEqual(session.grant(STAMP), session.read.return_value)
        self.assertEqual(session.permission_return, "fresh-read")
        session.read.assert_called_once_with()
        session.review.assert_not_called()
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")

    def test_destination_requires_visible_address_and_warning_beside_send(self):
        for index in (2, 3, 4):
            session = self.send_session()
            session.wait = Mock(return_value=True)
            root, content = session.popup_rows.return_value
            content[index]["states"].discard("SHOWING")
            with self.failure("firefox-destination"):
                session.send_once()
            session.key.assert_not_called()
        for text in ("Another inbox", "Browser inbox elsewhere"):
            session = self.send_session()
            session.wait = Mock(return_value=True)
            session.popup_rows.return_value[1][3]["text"] = text
            with self.failure("firefox-destination"):
                session.send_once()
            session.key.assert_not_called()
        session = self.send_session()
        session.wait = Mock(return_value=True)
        session.popup_rows.return_value[1].append(row("Saving upgrades the inbox. Older Kareero can’t open it."))
        with self.failure("firefox-destination"):
            session.send_once()
        session.key.assert_not_called()

    def test_focused_send_outline_must_fit_the_popup(self):
        session = self.send_session()
        session.wait = Mock(return_value=True)
        session.popup_rows.return_value[1][0]["rect"] = (10, 555, 350, 44)
        with self.failure("firefox-destination"):
            session.send_once()
        session.key.assert_not_called()

    def test_uncertain_reply_records_the_send_and_never_activates_again(self):
        session = self.send_session()
        session.wait = Mock(side_effect=[True, True, CheckFailure("firefox-unconfirmed-send")])
        with self.failure("firefox-unconfirmed-send"):
            session.send_once()
        self.assertTrue(session.send_started)
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:9]))
        session.key.assert_called_once_with("Return", "firefox-unconfirmed-send")
        with self.failure("firefox-duplicate-send"):
            session.send_once()
        session.key.assert_called_once()
        session.grant.assert_called_once_with(STAMP)

    def test_focused_local_destination_is_required_before_any_send(self):
        session = self.send_session()
        session.wait = Mock(return_value=True)
        root, content = session.popup_rows.return_value
        content[0]["description"] = "Send an employer application."
        with self.failure("firefox-destination"):
            session.send_once()
        self.assertFalse(session.send_started)
        session.key.assert_not_called()
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:7]))

    def test_successful_send_returns_the_observation_and_does_not_close_the_browser(self):
        session = self.send_session()
        session.wait = Mock(return_value=True)
        self.assertEqual(session.send_once(), STAMP)
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:-1]))
        self.assertFalse(session.closed)
        with self.failure("firefox-duplicate-send"):
            session.send_once()
        session.key.assert_called_once_with("Return", "firefox-unconfirmed-send")

    def test_incomplete_retirement_is_a_failure(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.process = Mock(pid=999)
        with patch.object(firefox, "group_gone", return_value=False), \
             patch.object(firefox, "descendants_gone", return_value=True), \
             patch.object(firefox.time, "monotonic", side_effect=[0, 9]):
            with self.failure("firefox-retirement"):
                session.require_retired()
        self.assertNotIn("firefox-closed", session.observations)


if __name__ == "__main__":
    unittest.main()
