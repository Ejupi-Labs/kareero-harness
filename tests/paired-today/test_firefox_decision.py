"""Offline checks for a review that ends before the permission request."""

from contextlib import nullcontext
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import paired_observer as comparison
from test_paired_observer import SOURCE, imports


class FirefoxDecision(unittest.TestCase):
    def stage(self, review=True):
        folder = self.enterContext(tempfile.TemporaryDirectory())
        driver = Path(folder) / "driver"
        comparison.stage_sources(SOURCE, driver, review=review)
        with self.assertRaises(comparison.PackageFailure):
            comparison.verify_stage(driver, review=not review)
        check, assets, _, today = self.enterContext(imports(driver))
        self.assertEqual(check.REVIEW_ONLY, review)
        self.pins = {name: "1" * length for name, length in check.PIN_LENGTHS.items()}
        self.browser = {**assets.REVIEWED, **dict.fromkeys(assets.RUNTIME_DIGESTS, "4" * 64),
                        "firefoxVersion": "153.0", "firefoxBuildId": "20261222000000"}
        self.check = check
        self.receipt = check.new_receipt(self.pins, firefox_assets=self.browser)
        return today

    def read(self, **edits):
        return self.check.checked_result({**self.receipt, **edits}, self.pins, 0, firefox_assets=self.browser)

    def test_isolated_review_closes_before_an_inbox_exists(self):
        today = self.stage()
        window = Mock(viewport={"width": 960, "height": 700})
        desktop = Mock()
        desktop.launch.return_value = nullcontext(window)
        browser = Mock(closed=True, observations=list(today.REVIEW_STEPS[6:-3]))
        verify = Mock(return_value=("goals", None))
        self.receipt["observations"].extend(self.check.FIREFOX_VISIT[:4])
        with patch.multiple(today, paired=Mock(return_value=nullcontext()), fixture=Mock(return_value=nullcontext()),
                            ReviewOnly=Mock(return_value=browser), create_goal=Mock(), verify_closed=verify):
            today.prove_review(desktop, Path("stage"), Path("firefox"), Path("home"), Path("workspace"), self.receipt)
        browser.review_only.assert_called_once_with()
        browser.retire.assert_called_once_with()
        browser.send_once.assert_not_called()
        browser.grant.assert_not_called()
        self.assertEqual(verify.call_count, 2)
        verify.assert_called_with(Path("workspace"), "goals")
        self.receipt["observations"].append("scope-retired")
        self.receipt.update(outcome="PASS", reason="complete")
        self.assertEqual(self.read(), self.receipt)
        for change in (dict(schema="paired-today-transfer-v3"), dict(permissionReturn="retained"),
                       dict(recordsSha256="a" * 64), dict(sharedNotice="text-visible"),
                       dict(cleanupIncomplete=True, cleanupOwners=["browser"]),
                       dict(observations=self.receipt["observations"][:-2]),
                       dict(observations=self.receipt["observations"] + ["firefox-send-activated"])):
            self.assertIsNone(self.read(**change))

    def test_no_permission_action_on_verified_focus_or_stale_input(self):
        today = self.stage()
        for fault in ("none", "stale", "grant", "send", "wrong-profile", "cleanup"):
            with self.subTest(fault=fault):
                session = today.ReviewOnly(Path("firefox"), Path("xpi"))
                session.observations = list(today.FIREFOX_STEPS[:5])
                session.permission_request_started = fault == "grant"
                session.send_started = fault == "send"
                session.permission_snapshot = Mock(return_value=["original"])
                session.preopen_notification = ("context", None)
                session.preopen_popup = session.preopen_tree = object()
                session.process = SimpleNamespace(pid=99)
                focused = SimpleNamespace(context="context", notification=None,
                                          target="choice", popup=("root",), content="fields",
                                          focus_ancestors=(), focus=(1,), at_target=True)
                final = SimpleNamespace(**vars(focused))
                if fault == "stale":
                    final.focus = (2,)
                session.permission_request_view = Mock(side_effect=[focused, focused, final])
                session.key = Mock()
                session.closing_surface = Mock()
                session.check_departure = Mock()
                if fault == "wrong-profile":
                    session.check_departure.side_effect = today.CheckFailure(today.REVIEW_EXIT)
                session.quit_verified_window = Mock()
                if fault == "cleanup":
                    session.quit_verified_window.side_effect = today.CheckFailure("firefox-retirement")
                with patch("installed_firefox_popup.permission_context", return_value="context"):
                    if fault == "none":
                        session.leave_review("stamp")
                        self.assertEqual(session.check_departure.call_count, 2)
                        session.quit_verified_window.assert_called_once_with()
                    else:
                        with self.assertRaises(today.CheckFailure):
                            session.leave_review("stamp")
                keys = [call.args[0] for call in session.key.call_args_list]
                self.assertEqual(keys, ["Escape"] if fault in ("none", "wrong-profile", "cleanup") else [])
                if fault not in ("none", "cleanup"):
                    session.quit_verified_window.assert_not_called()

    def test_only_the_original_fixture_and_notification_can_precede_quit(self):
        today = self.stage()
        session = today.ReviewOnly(Path("browser"), Path("addon"))
        session.process = SimpleNamespace(pid=7)
        session.preopen_tree = tree = SimpleNamespace(selected="fixture", nodes=())
        session.permission_context = "context"
        session.preopen_notification = ("context", None)
        session.fixture_selected = Mock(return_value=True)
        session.current_permission = Mock(return_value=("absent", None))
        with patch.multiple("installed_firefox_popup", popup=Mock(return_value=(None, [])),
                            native=Mock(return_value=[]), disputed_permission_window=Mock(return_value=False),
                            permission_context=Mock(return_value="context")):
            session.check_departure(([], {}, tree), ((), "popup", 7))
            for fault in ("profile", "tab", "live", "retained", "notification"):
                with self.subTest(fault=fault), self.assertRaises(today.CheckFailure):
                    session.permission_context = "other" if fault == "profile" else "context"
                    session.fixture_selected.return_value = fault != "tab"
                    session.current_permission.return_value = ("live" if fault == "live" else "absent", None)
                    session.preopen_notification = ("context", "original" if fault == "notification" else None)
                    rows = [{"owner": 7, "native_path": "popup"}] if fault == "retained" else []
                    session.check_departure((rows, {}, tree), ((), "popup", 7))

    def test_notice_categories_never_authorize_a_close(self):
        today = self.stage(False)
        check = self.check
        reason = check.firefox_late_quit_notice_refusal(check.LateQuitNoticeEvidence.SHARED_MARKUP)
        steps = list(check.FIREFOX_VISIT[:check.FIREFOX_VISIT.index("firefox-closed")])
        self.receipt.update(reason=reason, outcome="FAIL", observations=steps,
                            recordsSha256="f" * 64, permissionReturn="retained",
                            viewports=[dict(width=960, height=700)] * 4)
        viewport = (0, 0, 960, 700)
        for kind, marks in (("text", {"description"}), ("actions", {"button-host"}),
                            ("mixed", {"allow", "caption"})):
            for mode, states in (("visible", {"SHOWING", "VISIBLE"}), ("interactive", {"FOCUSED"}),
                                 ("inactive", set())):
                row = dict(role="notification", permission_marks=marks, permission_marks_complete=True,
                           permission_attributes="complete-marked", states=states, path=(0,))
                detail = today.shared_notice_detail([row], [row], viewport)
                self.assertEqual(detail, kind + "-" + mode)
                self.assertIsNotNone(self.read(sharedNotice=detail))
                self.assertIsNone(self.read(sharedNotice=detail, outcome="PASS", reason="complete",
                                            observations=list(check.FIREFOX_VISIT)))
                self.assertIsNone(self.read(sharedNotice=detail, observations=steps[:-1]))
                wrong = dict(row, path=(1,), permission_marks_complete=False)
                self.assertEqual(today.shared_notice_detail([row, wrong], [row, wrong], viewport), "ambiguous")
        other = dict(row, path=(1,), permission_marks={"caption"})
        self.assertEqual(today.shared_notice_detail([row, other], [row, other], viewport), "ambiguous")
        conflict = dict(row, permission_marks={"allow", "deny"})
        self.assertEqual(today.shared_notice_detail([conflict], [conflict], viewport), "ambiguous")
        self.assertIsNone(self.read(sharedNotice="free text"))
        self.assertIsNone(self.read(sharedNotice=None))

    def test_existing_late_refusal_is_retained_without_a_second_sample_or_key(self):
        today = self.stage(False)
        import installed_firefox_popup as popup
        session = today.FirefoxSession(Path("browser"), Path("addon"))
        session.process = SimpleNamespace(pid=7)
        context = ("registration", ((0,), "application", 7))
        session.permission_prior = SimpleNamespace(context=context, notification=((0, 1), "prior", 7))
        session.permission_request_started = session.permission_click_started = True
        session.permission_click_completed = session.close_started = True
        session.completed_permission_blank = Mock(return_value=None)
        session.key = Mock()
        session.snapshot = Mock()
        prior = dict(path=(0, 1), native_path="prior", owner=7)
        other = dict(path=(0, 2), native_path="other", owner=7, role="notification",
                     permission_marks={"button-host"}, permission_marks_complete=True,
                     permission_attributes="complete-marked", states={"FOCUSED"})
        frame = {"path": (0, 0), "client_rect": (0, 0, 960, 700)}
        inventory = Mock(return_value=[prior, other])
        evidence = Mock(return_value=popup.LateQuitNoticeEvidence.SHARED_MARKUP)
        with patch.multiple(popup, close_notification_inventory=inventory,
                            permission_context=Mock(return_value=context),
                            native=Mock(return_value=[prior, other]),
                            disputed_permission_window=Mock(return_value=False),
                            quit_notice_evidence=evidence):
            with self.assertRaises(today.CheckFailure) as result:
                session.prequit_permission_clear([prior, other], frame, object(),
                                                 popup.QuitPermissionStage.BEFORE_DISMISSAL)
        self.assertEqual(result.exception.reason,
                         popup.firefox_late_quit_notice_refusal(popup.LateQuitNoticeEvidence.SHARED_MARKUP))
        self.assertEqual(session.shared_notice, "actions-interactive")
        session.key.assert_not_called()
        session.snapshot.assert_not_called()
        self.assertEqual(inventory.call_count, 1)
        self.assertEqual(evidence.call_count, 1)

    def test_transfer_still_requires_the_reviewed_permission_choice_once(self):
        today = self.stage(False)
        session = today.FirefoxSession(Path("browser"), Path("addon"))
        session.observations = list(today.FIREFOX_STEPS[:5])
        session.focus_review_choice = Mock()
        session.key = Mock()
        offer = object()
        session.wait_permission_offer = Mock(return_value=offer)
        session.click_permission_offer = Mock()
        session.grant_native_offer("rows", "stamp")
        session.focus_review_choice.assert_called_once_with("rows", "stamp")
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")
        self.assertEqual(session.observations, list(today.FIREFOX_STEPS[:6]))
        self.assertIs(session.permission_prior, offer)
        self.assertEqual(session.click_permission_offer.call_count, 1)
