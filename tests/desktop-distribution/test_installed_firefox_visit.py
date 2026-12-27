"""Admit only the complete observed toolbar transfer and four desktop visits."""

import copy
from contextlib import nullcontext
import importlib.util
import json
from pathlib import Path
import tempfile
import sys
from types import SimpleNamespace
from unittest.mock import Mock, call, patch
import unittest

import installed_inbox_check as check
from test_installed_firefox_assets import expected_pins
from test_installed_inbox_window import ENABLED, controls, record, window as inbox_window


class FirefoxReceiptTests(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * width for name, width in check.PIN_LENGTHS.items()}
        self.browser = expected_pins()
        self.result = check.new_receipt(self.pins, firefox_assets=self.browser)
        self.result.update(outcome='PASS', reason='complete',
                           observations=list(check.FIREFOX_VISIT),
                           viewports=[{'width': 960, 'height': 700} for _ in range(4)],
                           recordsSha256='b' * 64, permissionReturn='retained')

    def verify(self, receipt):
        return check.checked_result(receipt, self.pins, 0, firefox_assets=self.browser)

    def test_require_every_step_and_full_pair_of_builds(self):
        self.assertEqual(self.result['schema'], 'installed-firefox-listing-v3')
        self.assertIsNone(self.verify(dict(self.result, schema='installed-firefox-listing-v2')))
        self.assertEqual(self.verify(self.result), self.result)
        self.assertIsNone(check.checked_result(self.result, self.pins, 0))
        self.assertIsNone(check.checked_result(self.result, self.pins, 0, documents=True))
        self.assertIsNone(check.checked_result(self.result, self.pins, 125, firefox_assets=self.browser))
        for key in self.browser:
            changed = copy.deepcopy(self.result)
            changed['browser'][key] = 'other'
            self.assertIsNone(self.verify(changed))
        self.assertNotIn('support-without-inbox', self.result['observations'])
        for phase in ('two-goals-created', 'firefox-paired-addon-loaded', 'firefox-unread-preview',
                      'firefox-native-grant-observed', 'firefox-send-activated', 'firefox-receipt-confirmed',
                      'deferred-with-focus', 'first-records-verified', 'pending-after-restart',
                      'linked-to-earlier-goal', 'fourth-window', 'newer-goal-empty',
                      'original-listing-reopened', 'pairing-removed', 'scope-retired'):
            self.assertEqual(self.result['observations'].count(phase), 1)
        for i in range(len(self.result['observations'])):
            changed = copy.deepcopy(self.result)
            del changed['observations'][i]
            self.assertIsNone(self.verify(changed))

    def test_only_the_firefox_v2_handoff_and_exact_refusal_boundaries_are_accepted(self):
        steps = self.result['observations']
        at = steps.index('linked-to-earlier-goal') + 1
        marks = ['firefox-prepare-focused', 'firefox-original-editor-opened', 'firefox-listing-returned']
        self.assertEqual(steps[at:at + 4], [*marks, 'third-window-closed'])
        legacy = steps[:at] + steps[at + len(marks):]
        for changed in (dict(self.result, schema='installed-firefox-listing-v1'),
                        dict(self.result, observations=legacy),
                        dict(self.result, originalReceipt='private'),
                        dict(self.result, observations=steps[:at] + marks[::-1] + steps[at + len(marks):]),
                        dict(self.result, observations=steps[:at] + ['manual-navigation'] + steps[at:]),
                        dict(self.result, observations=steps[:at + 1] + [marks[0]] + steps[at + 1:])):
            self.assertIsNone(self.verify(changed))
        for offset, reason in enumerate(('firefox-prepare-focus', 'firefox-original-editor', 'firefox-listing-return')):
            stopped = dict(self.result, outcome='FAIL', reason=reason, observations=steps[:at + offset],
                           viewports=self.result['viewports'][:3])
            self.assertEqual(self.verify(stopped), stopped)
            self.assertFalse(check.accepted(stopped))
            for wrong in (at + offset - 1, at + offset + 1):
                self.assertIsNone(self.verify(dict(stopped, observations=steps[:wrong])))
            self.assertIsNone(self.verify(dict(stopped, reason=reason + ' private value')))
            self.assertNotIn(reason, check.contract(False, False, saved_search=True)[2])
        self.assertEqual(check.contract(False, False, saved_search=True)[0], 'installed-browser-saved-search-return-v2')

    def test_cold_reopen_refusals_belong_only_to_the_fourth_window_prefix(self):
        steps = self.result['observations']
        end = steps.index('newer-goal-empty') + 1
        self.assertEqual(end, 36)
        for suffix in ('ready', 'focus', 'activate', 'opened', 'title', 'employer',
                       'address', 'excerpt', 'capture', 'source',
                       *(f'{stage}-{condition}' for stage in ('initial', 'final')
                         for condition in ('goal-group', 'button', 'collapsed', 'prepare', 'facts',
                                           'title', 'employer', 'address', 'excerpt', 'capture', 'source'))):
            reason = 'goal-reopen-' + suffix
            stopped = dict(self.result, outcome='FAIL', reason=reason, observations=steps[:end])
            self.assertEqual(self.verify(stopped), stopped)
            self.assertIsNone(self.verify(dict(self.result, reason=reason)))
            self.assertNotIn(reason, check.contract(False, False)[2])
            for wrong in (end - 1, end + 1):
                self.assertIsNone(self.verify(dict(stopped, observations=steps[:wrong])))
            self.assertNotIn(reason, check.contract(False, False, saved_search=True)[2])
            self.assertIsNone(self.verify(dict(stopped, reason=reason + '-changed')))

    def test_deny_unexpected_data_duplicate_action_and_wrong_view(self):
        for key, value in (('profile', 'private'), ('recordsSha256', None),
                           ('viewports', self.result['viewports'][:3])):
            self.assertIsNone(self.verify({**self.result, key: value}))
        for index in range(4):
            changed = copy.deepcopy(self.result)
            changed['viewports'][index]['height'] = 681
            self.assertIsNone(self.verify(changed))
        changed = copy.deepcopy(self.result)
        steps = changed['observations']
        steps.insert(steps.index('firefox-send-activated'), 'firefox-send-activated')
        self.assertIsNone(self.verify(changed))

    def test_preserve_interruption_without_asserting_success_or_leaking_details(self):
        send = self.result['observations'].index('firefox-send-activated')
        self.result.update(outcome='FAIL', reason='firefox-unconfirmed-send',
                           observations=self.result['observations'][:send + 1],
                           viewports=self.result['viewports'][:2], recordsSha256=None)
        self.assertEqual(self.verify(self.result), self.result)
        self.assertFalse(check.accepted(self.result))
        self.result['reason'] = 'unbounded reason'
        self.assertIsNone(self.verify(self.result))

    def test_close_actor_refusals_are_admitted_only_at_the_final_checkpoint(self):
        end = self.result['observations'].index('original-records-unchanged') + 1
        stopped = dict(self.result, outcome='FAIL')
        for reason in check.FIREFOX_CLOSE_ACTOR_REFUSALS:
            with self.subTest(reason=reason):
                current = dict(stopped, reason=reason, observations=self.result['observations'][:end])
                self.assertEqual(self.verify(current), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(self.verify(dict(current, recordsSha256=None)))
                self.assertIsNone(self.verify(dict(current, reason=reason + " private value")))
                for wrong in (end - 1, end + 1):
                    self.assertIsNone(self.verify(dict(current, observations=self.result['observations'][:wrong])))

    def test_permission_presentation_refusals_keep_the_exact_handoff_and_close_receipt_prefix(self):
        steps = self.result["observations"]
        handoff_end = steps.index("firefox-receipt-confirmed") + 1
        close_end = steps.index("original-records-unchanged") + 1
        handoff = dict(self.result, outcome="FAIL", observations=steps[:handoff_end],
                       viewports=self.result["viewports"][:2], recordsSha256=None)
        close = dict(self.result, outcome="FAIL", observations=steps[:close_end])
        for stage in ("before-dismissal", "after-dismissal", "final"):
            for scope in ("sole", "additional"):
                for evidence in ("choice-shown", "presented", "hidden-retired", "hidden-unbound", "ambiguous"):
                    detail = f"permission-{stage}-notification-{scope}-permission-{evidence}"
                    for boundary, earned, crossed, end in (
                            ("handoff", handoff, close, handoff_end), ("close", close, handoff, close_end)):
                        reason = f"firefox-{boundary}-{detail}"
                        with self.subTest(reason=reason):
                            stopped = dict(earned, reason=reason)
                            self.assertEqual(self.verify(stopped), stopped)
                            self.assertFalse(check.accepted(stopped))
                            self.assertIsNone(self.verify(dict(crossed, reason=reason)))
                            self.assertIsNone(self.verify(dict(stopped, reason=reason + "-synthetic-detail")))
                            self.assertIsNone(self.verify(dict(stopped, reason=reason + ":synthetic")))
                            self.assertIsNone(self.verify(dict(stopped, outcome="PASS")))
                            self.assertIsNone(self.verify(dict(stopped, permissionReturn=None)))
                            self.assertIsNone(self.verify(dict(stopped, observationDetail="synthetic")))
                            for wrong in (end - 1, end + 1):
                                self.assertIsNone(self.verify(dict(stopped, observations=steps[:wrong])))

        # Existing complete receipts and the closed historical diagnostic keep
        # their meanings across the new diagnostic vocabulary.
        legacy = dict(close, reason="firefox-close-permission-before-dismissal-notification-additional-permission")
        self.assertEqual(self.verify(legacy), legacy)
        self.assertEqual(self.verify(self.result), self.result)

    def test_refined_late_notice_reasons_require_the_exact_first_close_prefix(self):
        steps = self.result["observations"]
        handoff_end = steps.index("firefox-receipt-confirmed") + 1
        close_end = steps.index("original-records-unchanged") + 1
        close = dict(self.result, outcome="FAIL", observations=steps[:close_end])
        handoff = dict(close, observations=steps[:handoff_end], recordsSha256=None,
                       viewports=self.result["viewports"][:2])
        prefix = "firefox-close-permission-before-dismissal-notification-additional-permission-"
        for suffix in ("shared-markup", "partial-presentation", "geometry-unavailable", "geometry-outside",
                       "conflicting-evidence", "mixed-evidence"):
            with self.subTest(suffix=suffix):
                reason = prefix + suffix
                stopped = dict(close, reason=reason)
                self.assertEqual(self.verify(stopped), stopped)
                self.assertFalse(check.accepted(stopped))
                self.assertIsNone(self.verify(dict(stopped, reason=reason + "-invented")))
                self.assertIsNone(self.verify(dict(stopped, outcome="PASS")))
                self.assertIsNone(self.verify(dict(stopped, permissionReturn=None)))
                self.assertIsNone(self.verify(dict(stopped, observations=steps[:close_end - 1])))
                self.assertIsNone(self.verify(dict(stopped, observations=steps[:close_end + 1])))
                self.assertIsNone(self.verify(dict(stopped, reason=reason.replace("-additional-", "-sole-"))))
                for stage in ("after-dismissal", "final"):
                    self.assertIsNone(self.verify(dict(stopped, reason=reason.replace("before-dismissal", stage))))
                self.assertIsNone(self.verify(dict(handoff, reason=reason)))
                self.assertIsNone(self.verify(dict(handoff, reason=reason.replace("firefox-close-", "firefox-handoff-", 1))))

    def test_permission_return_is_bounded_and_only_follows_the_observed_grant(self):
        self.assertEqual(self.verify({**self.result, 'permissionReturn': 'fresh-read'}),
                         {**self.result, 'permissionReturn': 'fresh-read'})
        for track in (None, '', 'granted-again', True, ['retained'], {'raw': 'text'}):
            self.assertIsNone(self.verify({**self.result, 'permissionReturn': track}))
        missing = dict(self.result)
        del missing['permissionReturn']
        self.assertIsNone(self.verify(missing))
        native = self.result['observations'].index('firefox-native-grant-observed')
        self.result.update(outcome='FAIL', reason='firefox-destination',
                           observations=self.result['observations'][:native + 1],
                           viewports=self.result['viewports'][:2], recordsSha256=None)
        self.assertIsNone(self.verify(self.result))
        self.result['permissionReturn'] = None
        self.assertEqual(self.verify(self.result), self.result)

    def test_request_refusals_are_closed_and_require_the_reviewed_pregrant_stage(self):
        steps = self.result['observations']
        end = steps.index('firefox-native-grant-observed')
        for detail in ('context', 'popup', 'notification', 'focus', 'focus-timeout', 'acquisition', 'offer-changed'):
            reason = ('firefox-permission-request-' if detail == 'offer-changed' else 'firefox-permission-pre-request-') + detail
            current = dict(self.result, outcome='FAIL', reason=reason, observations=steps[:end], permissionReturn=None,
                           viewports=self.result['viewports'][:2], recordsSha256=None)
            self.assertEqual(self.verify(current), current)
            self.assertFalse(check.accepted(current))
            self.assertIsNone(self.verify(dict(current, reason=reason + " private value")))
            for wrong in (end - 1, end + 1):
                self.assertIsNone(self.verify(dict(current, observations=steps[:wrong])))

    def test_interrupted_question_reasons_require_exact_failed_reviewed_prefix(self):
        steps = self.result['observations']
        end = steps.index('firefox-native-grant-observed')
        for detail in ('pending-after-complete', 'pending-conflict', 'first-completion-conflict',
                       'complete-mismatch', 'offer-disappeared', 'offer-classified-changed',
                       *('complete-mismatch-' + dimension for dimension in (
                           'topology', 'wording', 'eligibility', 'focus', 'geometry', 'evidence', 'mixed',
                           'focus-geometry', 'multiple-owners', 'multiple-wording', 'multiple-eligibility',
                           'multiple-evidence', 'unclassified'))):
            with self.subTest(detail=detail):
                reason = 'firefox-permission-request-' + detail
                failure = dict(self.result, outcome='FAIL', reason=reason, observations=steps[:end],
                               permissionReturn=None, viewports=self.result['viewports'][:2], recordsSha256=None)
                self.assertEqual(self.verify(failure), failure)
                self.assertFalse(check.accepted(failure))
                self.assertNotIn(reason, check.contract(False, False)[2])
                self.assertNotIn(reason, check.contract(False, False, saved_search=True)[2])
                for wrong in range(len(steps) + 1):
                    if wrong != end:
                        self.assertIsNone(self.verify(dict(failure, observations=steps[:wrong])))
                for malformed in (
                    dict(failure, observations=steps[:end - 2] + steps[end - 1:end]),
                    dict(failure, reason=reason + ' private value'),
                    dict(failure, permissionReturn='retained'),
                    dict(failure, outcome='PASS'),
                    dict(self.result, reason=reason),
                    dict(failure, rawOffer='private value'),
                ):
                    self.assertIsNone(self.verify(malformed))

    def test_offer_diagnostics_end_after_review_and_before_grant_evidence(self):
        index = self.result['observations'].index('firefox-native-grant-observed')
        blocked = dict(self.result, outcome='FAIL', observations=self.result['observations'][:index],
                       recordsSha256=None, viewports=self.result['viewports'][:2], permissionReturn=None)
        reasons = ('before-inactive', 'before-incomplete', 'offer-inactive', 'offer-container',
                   'offer-wording-missing', 'offer-wording-hidden', 'offer-choice-missing', 'offer-choice-hidden',
                   'offer-clipped', 'offer-disabled', 'offer-unconfirmed')
        for label in reasons:
            with self.subTest(condition=label):
                failure = dict(blocked, reason='firefox-permission-' + label)
                self.assertEqual(self.verify(failure), failure)
                self.assertFalse(check.accepted(failure))
                for end in (index - 1, index + 1):
                    self.assertIsNone(self.verify(dict(failure, observations=self.result['observations'][:end])))
                self.assertIsNone(self.verify(dict(failure, reason=failure['reason'] + ' extra')))
                self.assertIsNone(self.verify(dict(failure, permissionReturn='retained')))

    def test_permission_return_diagnostics_keep_the_native_offer_and_no_receipt(self):
        native = self.result['observations'].index('firefox-native-grant-observed')
        self.result.update(outcome='FAIL', observations=self.result['observations'][:native + 1],
                           viewports=self.result['viewports'][:2], recordsSha256=None, permissionReturn=None)
        reasons = ('firefox-permission-prompt-present', 'firefox-permission-prompt-unsettled',
                   'firefox-permission-prompt-stale', 'firefox-permission-offer-ambiguous',
                   'firefox-permission-offer-changed', 'firefox-permission-popup-absent',
                   'firefox-permission-off', 'firefox-permission-checking', 'firefox-permission-unavailable',
                   'firefox-permission-allowed-offscreen', 'firefox-permission-unread-incomplete',
                   'firefox-permission-evidence', 'firefox-permission-conflict')
        for reason in reasons:
            with self.subTest(reason=reason):
                failed = dict(self.result, reason=reason)
                self.assertEqual(self.verify(failed), failed)
                self.assertFalse(check.accepted(failed))
                self.assertIsNone(self.verify(dict(failed, permissionReturn='fresh-read')))
                self.assertIsNone(self.verify(dict(failed, reason=reason + ' private detail')))


class FirefoxTransferTests(unittest.TestCase):
    def setUp(self):
        import installed_firefox_visit
        self.visit = installed_firefox_visit
        self.temps = tempfile.TemporaryDirectory()
        self.addCleanup(self.temps.cleanup)
        self.home = Path(self.temps.name)
        self.workspace = self.home / '.local/share/com.ejupilabs.kareero'

    def test_handoff_runs_on_the_same_browser_before_desktop_return_and_inbox(self):
        visit = self.visit
        for outcome in ("accepted", "failed"):
            with self.subTest(outcome=outcome):
                timeline = []
                session = Mock()
                observations = session.observations = []
                session.permission_return = 'retained'
                steps = check.FIREFOX_STEPS
                verified = steps.index('firefox-receipt-confirmed') + 1
                failure = check.CheckFailure('firefox-handoff-window-focus')
                stop = check.CheckFailure('test-stop-after-first-inbox-read')
                receipt = {'observations': [], 'package': {'receiverSha256': 'a' * 64}}

                def send_once():
                    timeline.append("send")
                    observations.extend(steps[:verified])
                    return "verified stamp"

                def dismiss_receipt():
                    timeline.append("handoff")
                    if outcome == "failed":
                        raise failure
                    observations.append('firefox-receipt-dismissed')

                def waiting(window, stamp):
                    timeline.append("inbox")
                    self.assertEqual(stamp, "verified stamp")
                    self.assertEqual(receipt['observations'][-1], 'firefox-receipt-dismissed')
                    raise stop

                session.send_once.side_effect = send_once
                session.dismiss_receipt.side_effect = dismiss_receipt
                factory = Mock(return_value=session)
                native_modules = {
                    'installed_firefox_popup': SimpleNamespace(FirefoxSession=factory),
                    'installed_inbox_window': SimpleNamespace(create_goal=Mock(), earlier_goal=Mock(),
                                                              later_goal_empty=Mock()),
                }
                with (patch.dict(sys.modules, native_modules),
                      patch.object(visit, 'visit', side_effect=lambda *_: nullcontext(Mock())),
                      patch.object(visit, 'paired', return_value=nullcontext()),
                      patch.object(visit, 'fixture', return_value=nullcontext()),
                      patch.object(visit, 'verify_closed', return_value=((), None)),
                      patch.object(visit, 'return_to_desktop', side_effect=lambda _: timeline.append("desktop")),
                      patch.object(visit, 'waiting_item', side_effect=waiting)):
                    with self.assertRaises(check.CheckFailure) as error:
                        visit.prove_firefox(Mock(), self.home, Path('/synthetic-firefox'),
                                            self.home, self.workspace, receipt)
                self.assertIs(error.exception, failure if outcome == "failed" else stop)
                self.assertEqual(timeline, ["send", "handoff"] + (["desktop", "inbox"] if outcome == "accepted" else []))
                self.assertEqual(receipt['permissionReturn'], 'retained')
                self.assertEqual(receipt['observations'].count('firefox-receipt-confirmed'), 1)
                factory.assert_called_once_with(Path('/synthetic-firefox'), self.home / visit.XPI)
                session.close.assert_not_called()
                session.retire.assert_called_once()

    def test_refuse_an_occupied_firefox_native_slot_before_pairing(self):
        manifest = self.home / '.mozilla/native-messaging-hosts/com.ejupilabs.kareero.listing.json'
        manifest.parent.mkdir(parents=True)
        manifest.symlink_to(self.home / 'nowhere')
        with patch.object(self.visit, 'command') as run:
            with self.assertRaisesRegex(check.CheckFailure, 'firefox-native-conflict'):
                with self.visit.paired(self.home, self.workspace, 'b' * 64):
                    self.fail('unexpected pairing')
            run.assert_not_called()
        self.assertTrue(manifest.is_symlink())

    def test_the_manifest_must_authorize_only_the_reviewed_extension_and_actual_host(self):
        host = self.workspace / 'native-messaging/kareero-listing-host'
        expected = {'name': 'com.ejupilabs.kareero.listing', 'description': 'Review a browser listing in Kareero',
                    'type': 'stdio', 'path': str(host), 'allowed_extensions': ['listing-inbox@kareero.org']}
        self.assertTrue(self.visit.firefox_manifest(json.dumps(expected).encode(), host))
        for change in ({'path': '/alternate'}, {'allowed_extensions': ['listing-inbox@kareero.org', 'other@invalid']},
                       {'allowed_origins': ['*']}, {'name': 'com.ejupilabs.kareero'}):
            self.assertFalse(self.visit.firefox_manifest(json.dumps({**expected, **change}).encode(), host))
        self.assertFalse(self.visit.firefox_manifest(
            (json.dumps(expected)[:-1] + ', "type":"stdio"}').encode(), host))

    def test_an_empty_selection_or_another_destination_cannot_link(self):
        from installed_inbox_receipts import GOAL, OTHER_GOAL
        self.assertTrue(self.visit.exact_selection({'selected': [GOAL]}))
        self.assertTrue(self.visit.exact_selection({'text': GOAL, 'selected': []}))
        for candidate in ({}, {'selected': []}, {'selected': [OTHER_GOAL], 'text': GOAL},
                          {'selected': [GOAL, OTHER_GOAL]}, {'text': 'Destination · ' + GOAL}):
            self.assertFalse(self.visit.exact_selection(candidate))

    def native_driver(self):
        return SimpleNamespace(BUTTONS=('push button', 'button'), SELECTS=('combo box',),
            VISIBLE_TEXT_ROLES={'heading', 'paragraph', 'label', 'text', 'push button', 'button',
                                'description term', 'description value', 'section-text'},
            controls=controls, text_values=lambda row: {row['name'], row['text']} - {''})

    def test_earlier_goal_link_ends_at_confirmation_and_does_not_click_back(self):
        driver, window = self.native_driver(), Mock()
        selected = record('Saved goal', role='combo box', selected=[self.visit.GOAL])
        wrong = record('Saved goal', role='combo box', selected=[self.visit.OTHER_GOAL])
        link = record('Link to selected goal', description='Destination · ' + self.visit.GOAL)
        window.focus.side_effect = [wrong, link]
        window.snapshot.return_value = [selected, link]
        confirm = [record('Back ' + inbox_window.LINKED), record(inbox_window.LINKED, role='paragraph')]
        def wait(predicate, reason, **_):
            rows = confirm if predicate(confirm) else [selected, link]
            self.assertTrue(predicate(rows), reason)
            return rows
        window.wait.side_effect = wait
        with patch.dict(sys.modules, {'installed_desktop_window': driver, 'installed_inbox_window': inbox_window}):
            self.visit.confirm_earlier_goal(window)
        self.assertEqual(window.key.call_args_list, [call('End', 'inbox-link'), call('Return', 'inbox-link')])
        window.click.assert_called_once_with('Choose a goal', 'inbox-link')
        window.return_focus.assert_not_called()

    def linked_packet_rows(self, stamp, receipt, *, opened=False):
        visit = self.visit
        details = [record(visit.ADDRESS, role='paragraph'), record(visit.EXCERPT, role='paragraph')] if opened else []
        return [record('Application packet', role='heading'), record(visit.GOAL + ' · Browser', role='paragraph'),
                record(visit.TITLE, role='heading'), record(visit.EMPLOYER, role='paragraph'),
                record('Captured ' + stamp, role='paragraph'), record('Receipt', role='paragraph'),
                record(receipt, role='text'), record('Original listing', role='button'), *details,
                record('Add a career fact'), record('Back to listing')]

    def test_qualified_editor_binds_the_exact_cold_receipt_owner_and_original_details(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        receipt = '123e4567-e89b-42d3-a456-426614174001'
        other_receipt = record('123e4567-e89b-42d3-a456-426614174002', role='text')
        with patch.dict(sys.modules, {'installed_desktop_window': self.native_driver()}):
            for opened in (False, True):
                rows = self.linked_packet_rows(stamp, receipt, opened=opened)
                with self.subTest(opened=opened):
                    self.assertTrue(visit.linked_editor_ready(rows, stamp, receipt, opened=opened))
                    for wrong in ([*rows[:1], record(visit.OTHER_GOAL + ' · Browser', role='paragraph'), *rows[2:]],
                                  [*rows[:3], record('Another employer', role='paragraph'), *rows[4:]],
                                  [*rows[:6], other_receipt, *rows[7:]], [*rows[:7], other_receipt, *rows[7:]],
                                  [*rows[:-1], record('Back to listing', states=ENABLED), rows[-1]], [rows[0], *rows]):
                        self.assertFalse(visit.linked_editor_ready(wrong, stamp, receipt, opened=opened))
            rows = self.linked_packet_rows(stamp, receipt, opened=True)
            for changed in ([], [rows[8]], [record(visit.ADDRESS + '?other', role='paragraph'), rows[9]]):
                self.assertFalse(visit.linked_editor_ready([*rows[:8], *changed, *rows[10:]], stamp, receipt, opened=True))

    def test_linked_packet_requires_one_exact_visible_capture_phrase_in_its_own_scope(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        receipt = '123e4567-e89b-42d3-a456-426614174001'
        stale = record('Captured 2026-04-20T08:30:46.123Z', role='paragraph')
        with patch.dict(sys.modules, {'installed_desktop_window': self.native_driver()}):
            for opened in (False, True):
                rows = self.linked_packet_rows(stamp, receipt, opened=opened)
                employer, phrase = rows[3:5]
                repeated = [employer, {**phrase, 'text': phrase['name']}, record(phrase['name'], role='text')]
                visible_cases = {
                    'same visible phrase projected twice': [*rows[:3], *repeated, *rows[5:]],
                    'conflicting phrase hidden': [*rows[:5], {**stale, 'states': ENABLED - {'VISIBLE', 'SHOWING'}},
                                                  *rows[5:]],
                    'conflicting phrase outside this packet': [stale, *rows, stale],
                }
                for condition, candidate in visible_cases.items():
                    with self.subTest(opened=opened, condition=condition):
                        self.assertTrue(visit.linked_editor_ready(candidate, stamp, receipt, opened=opened))
                failures = {
                    'old combined caption and detached value': [
                        record(visit.EMPLOYER + ' · Captured', role='paragraph'), record(stamp, role='text')],
                    'detached caption and value': [
                        employer, record('Captured', role='paragraph'), record(stamp, role='text')],
                    'bare timestamp': [employer, record(stamp, role='text')],
                    'dropped phrase': [employer],
                    'hidden phrase': [employer, {**phrase, 'states': ENABLED - {'VISIBLE', 'SHOWING'}}],
                    'stale phrase': [employer, stale],
                    'phrase precedes employer': [phrase, employer],
                    'conflicting phrase before the exact phrase': [employer, stale, phrase],
                    'conflicting phrase after the exact phrase': [employer, phrase, stale],
                }
                for condition, byline in failures.items():
                    with self.subTest(opened=opened, condition=condition):
                        self.assertFalse(visit.linked_editor_ready([*rows[:3], *byline, *rows[5:]],
                                                                 stamp, receipt, opened=opened))
                for condition, outside in (
                    ('phrase before packet', [phrase, *rows[:4], *rows[5:]]),
                    ('phrase beyond Back', [*rows[:4], *rows[5:], phrase]),
                    ('employer beyond Back', [*rows[:3], *rows[4:], employer]),
                ):
                    with self.subTest(opened=opened, condition=condition):
                        self.assertFalse(visit.linked_editor_ready(outside, stamp, receipt, opened=opened))

    def test_linked_application_stops_at_the_first_disagreement_with_the_receipt_time(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        stale_stamp = '2026-04-20T08:30:46.123Z'
        original = visit.ObservedListing('123e4567-e89b-42d3-a456-426614174001', 'a' * 64)
        reason = 'firefox-original-editor'
        for stage in ('entry', 'after disclosure', 'both exact'):
            with self.subTest(stage=stage):
                window, mark, blank, focus = Mock(), Mock(), Mock(), Mock()
                before = self.linked_packet_rows(stale_stamp if stage == 'entry' else stamp, original.receipt_id)
                after = self.linked_packet_rows(stale_stamp if stage == 'after disclosure' else stamp,
                                                original.receipt_id, opened=True)
                window.wait.side_effect = lambda predicate, failure: visit.require(predicate(before), failure)
                window.snapshot.return_value = after
                with patch.dict(sys.modules, {
                    'installed_desktop_window': self.native_driver(),
                    'installed_inbox_window': SimpleNamespace(LINKED=inbox_window.LINKED, linked_focus=focus),
                    'installed_first_fact': SimpleNamespace(empty_application=blank),
                }):
                    if stage == 'both exact':
                        visit.open_linked_application(window, stamp, original, mark)
                    else:
                        with self.assertRaisesRegex(check.CheckFailure, '^' + reason + '$'):
                            visit.open_linked_application(window, stamp, original, mark)
                self.assertEqual(window.key.call_args_list, [call('Shift+Tab', 'firefox-prepare-focus'),
                                                             call('Return', reason)])
                if stage == 'entry':
                    window.disclose.assert_not_called()
                    window.observe.assert_not_called()
                    blank.assert_not_called()
                    window.snapshot.assert_not_called()
                else:
                    window.disclose.assert_called_once_with('Original listing', reason)
                    window.observe.assert_called_once_with(visit.ADDRESS, visit.EXCERPT, reason=reason)
                    blank.assert_called_once_with(window, visit.require, check_answers=True, reason=reason)
                    window.snapshot.assert_called_once_with()
                if stage == 'both exact':
                    window.click.assert_called_once_with('Back to listing', 'firefox-listing-return')
                    self.assertEqual(mark.call_args_list, [call('firefox-prepare-focused'),
                                                          call('firefox-original-editor-opened'),
                                                          call('firefox-listing-returned')])
                else:
                    window.click.assert_not_called()
                    mark.assert_called_once_with('firefox-prepare-focused')

    def test_linked_packet_wait_stops_on_a_settled_time_disagreement(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        stale_stamp = '2026-04-20T08:30:46.123Z'
        original = visit.ObservedListing('123e4567-e89b-42d3-a456-426614174001', 'a' * 64)
        reason = 'firefox-original-editor'
        exact = self.linked_packet_rows(stamp, original.receipt_id)
        stale = self.linked_packet_rows(stale_stamp, original.receipt_id)
        opened = self.linked_packet_rows(stamp, original.receipt_id, opened=True)
        loading = [exact[0], record('Loading the listing and saved versions…', role='paragraph'), exact[-1]]
        clock = SimpleNamespace()
        location = Path(__file__).with_name('installed_desktop_window.py')
        spec = importlib.util.spec_from_file_location('_firefox_desktop_window', location)
        desktop = importlib.util.module_from_spec(spec)
        repository = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        with patch.dict(sys.modules, {'pyatspi': SimpleNamespace(), 'gi': SimpleNamespace(repository=repository),
                                      'gi.repository': repository}):
            spec.loader.exec_module(desktop)

        for condition, first, may_wait in (
            ('loading', loading, True),
            ('stale time', stale, False),
            ('exact time plus conflicting visible time', [*exact[:5], stale[4], *exact[5:]], False),
        ):
            with self.subTest(condition=condition):
                window, mark, blank, focus = Mock(), Mock(), Mock(), Mock()
                window.snapshot.side_effect = [first, exact, opened]
                window.wait.side_effect = desktop.Window.wait.__get__(window)
                clock.monotonic = Mock(side_effect=[0, 0, 0, 16])
                clock.sleep = Mock()
                with patch.object(desktop, 'time', clock), patch.dict(sys.modules, {
                    'installed_desktop_window': desktop,
                    'installed_inbox_window': SimpleNamespace(LINKED=inbox_window.LINKED, linked_focus=focus),
                    'installed_first_fact': SimpleNamespace(empty_application=blank),
                }):
                    if may_wait:
                        visit.open_linked_application(window, stamp, original, mark)
                    else:
                        with self.assertRaisesRegex(check.CheckFailure, '^' + reason + '$'):
                            visit.open_linked_application(window, stamp, original, mark)

                self.assertEqual(window.key.call_args_list, [call('Shift+Tab', 'firefox-prepare-focus'),
                                                             call('Return', reason)])
                if may_wait:
                    self.assertEqual(window.snapshot.call_count, 3)
                    clock.sleep.assert_called_once_with(0.10)
                    window.disclose.assert_called_once_with('Original listing', reason)
                    blank.assert_called_once_with(window, visit.require, check_answers=True, reason=reason)
                    window.click.assert_called_once_with('Back to listing', 'firefox-listing-return')
                    self.assertEqual(mark.call_args_list, [call('firefox-prepare-focused'),
                                                          call('firefox-original-editor-opened'),
                                                          call('firefox-listing-returned')])
                else:
                    window.snapshot.assert_called_once_with()
                    clock.sleep.assert_not_called()
                    window.disclose.assert_not_called()
                    window.observe.assert_not_called()
                    blank.assert_not_called()
                    window.click.assert_not_called()
                    mark.assert_called_once_with('firefox-prepare-focused')

    def test_cold_reopen_checks_the_same_focused_button_before_one_return_and_reads_the_listing(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        name = f'Prepare or reopen CV and letter for {visit.TITLE}, from your browser, {visit.EMPLOYER} · Apr 20, 2026, 8:30 AM UTC'
        earlier = record(visit.GOAL, role='heading')
        button = record(visit.ODOO_GROUP)
        button['states'].update(('FOCUSED', 'SHOWING'))
        button['native_button'] = object()
        draft = [earlier, button]
        opened = [earlier, dict(button, states=button['states'] | {'EXPANDED'}),
                  record(visit.TITLE, role='heading'), record(name),
                  *(record(value, role='paragraph') for value in
                    (visit.EMPLOYER, visit.ADDRESS, visit.EXCERPT, stamp, visit.ODOO_SOURCE))]
        driver = self.native_driver()
        driver.in_view = lambda row, client: 'SHOWING' in row['states']
        facts = tuple(zip(('title', 'employer', 'address', 'excerpt', 'capture', 'source'),
                          (opened[2], *opened[4:])))
        missing_facts = [(field, [row for row in opened if row is not fact]) for field, fact in facts]
        for before, after, final, refused, returns in (
            (draft, opened, opened, None, 1),
            ([*draft, record(name)], opened, opened, 'goal-reopen-activate', 0),
            ([earlier, dict(button, states=button['states'] | {'EXPANDED'})],
             opened, opened, 'goal-reopen-activate', 0),
            ([earlier, dict(button, native_button=object())], opened, opened, 'goal-reopen-activate', 0),
            ([earlier, button, button], opened, opened, 'goal-reopen-activate', 0),
            ([record(visit.OTHER_GOAL, role='heading'), button], opened, opened, 'goal-reopen-activate', 0),
            (draft, draft, opened, 'goal-reopen-initial-prepare', 1),
            (draft, [*opened[:-1], record('Other source', role='paragraph')], opened, 'goal-reopen-initial-source', 1),
            (draft, opened, [earlier, button], 'goal-reopen-final-prepare', 1),
            (draft, [], opened, 'goal-reopen-opened', 1),
            (draft, opened, [], 'goal-reopen-opened', 1),
            (draft, [draft, opened], opened, None, 1),
            (draft, [draft, check.CheckFailure('goal-reopen-opened')], opened, 'goal-reopen-opened', 1),
            (draft, [opened[0], dict(opened[1], native_button=object()), *opened[2:]],
             opened, 'goal-reopen-initial-button', 1),
            (draft, [record(visit.OTHER_GOAL, role='heading'), *opened[1:]],
             opened, 'goal-reopen-initial-goal-group', 1),
            (draft, [*opened, record(visit.PREPARE + ' for another listing')],
             opened, 'goal-reopen-initial-prepare', 1),
            (draft, opened, [opened[0], dict(opened[1], states=button['states'] | {'COLLAPSED'}), *opened[2:]],
             'goal-reopen-final-collapsed', 1),
            (draft, opened, [opened[0], dict(opened[1], native_button=object()), *opened[2:]],
             'goal-reopen-final-button', 1),
            *((draft, bad, opened, f'goal-reopen-initial-{field}', 1) for field, bad in missing_facts),
            *((draft, opened, bad, f'goal-reopen-final-{field}', 1) for field, bad in missing_facts),
            (draft, [*opened, dict(opened[2])], opened, 'goal-reopen-initial-title', 1),
            (draft, opened, [*opened, dict(opened[2])], 'goal-reopen-final-title', 1),
            (draft, [*opened, *(dict(fact) for _, fact in facts[1:])], opened, None, 1),
            (draft, opened, [*opened, *(dict(fact) for _, fact in facts[1:])], None, 1),
            (draft, opened, [*opened[:4], *opened[6:]], 'goal-reopen-final-employer', 1),
        ):
            with self.subTest(refused=refused):
                window = Mock()
                window.focus.return_value = button
                window.snapshot.side_effect = [before, final]
                def wait(predicate, reason):
                    if reason == 'goal-reopen-ready':
                        return draft
                    frames = after if after and isinstance(after[0], list) else [after]
                    for rows in frames:
                        if isinstance(rows, check.CheckFailure):
                            raise rows
                        if rows and predicate(rows):
                            return rows
                    raise check.CheckFailure(reason)

                window.wait.side_effect = wait
                activated = Mock()

                def key(key_name, reason, before_dispatch):
                    before_dispatch()
                    activated(key_name)

                window.key.side_effect = key
                with patch.dict(sys.modules, {'installed_desktop_window': driver}):
                    if refused:
                        with self.assertRaisesRegex(check.CheckFailure, '^' + refused + '$'):
                            visit.reopen_original_listing(window, stamp)
                    else:
                        visit.reopen_original_listing(window, stamp)
                        window.observe.assert_called_once()
                        self.assertEqual(window.observe.call_args.args,
                                         (visit.TITLE, visit.EMPLOYER, visit.ADDRESS, visit.EXCERPT, stamp, visit.ODOO_SOURCE))
                self.assertEqual(activated.call_args_list, [call('Return')] * returns)
                if final == []:
                    window.observe.assert_called_once()
                    self.assertEqual(window.observe.call_args.args,
                                     (visit.TITLE, visit.EMPLOYER, visit.ADDRESS, visit.EXCERPT, stamp, visit.ODOO_SOURCE))
                    self.assertEqual(window.snapshot.call_count, 2)
                if not returns:
                    window.observe.assert_not_called()
                window.disclose.assert_not_called()

    def test_original_return_requires_one_odoo_action_under_the_earlier_goal(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        name = f'Prepare or reopen CV and letter for {visit.TITLE}, from your browser, {visit.EMPLOYER} · Apr 20, 2026, 8:30 AM UTC'
        action = visit.odoo_saved_action()
        self.assertIsNotNone(action.fullmatch(name))
        for crossed in (name + ' · Reference other', name.replace(visit.EMPLOYER, 'Another employer'),
                        name.replace('Apr 20, 2026, 8:30 AM', 'unexpected'), name.replace('UTC', 'PDT')):
            self.assertIsNone(action.fullmatch(crossed))
        rows = [record(visit.GOAL, role='heading'), record('From your browser, 1 linked', role='button'),
                record(visit.TITLE, role='heading'), record(visit.EMPLOYER, role='paragraph'),
                record(visit.EXCERPT, role='paragraph'), record(visit.ADDRESS, role='paragraph'),
                record(stamp, role='paragraph'), record('Odoo recruitment', role='paragraph'), record(name)]
        with patch.dict(sys.modules, {'installed_desktop_window': self.native_driver()}):
            self.assertTrue(visit.odoo_listing_ready(rows, stamp))
            for wrong in ([record(visit.OTHER_GOAL, role='heading'), *rows[1:]], [*rows, rows[-1]],
                          [*rows, record(name.replace(visit.TITLE, 'Other title'))], [*rows[:-1], record(name + ' · Reference other')],
                          [*rows[:5], record(visit.ADDRESS + '?alternate', role='paragraph'), *rows[6:]]):
                self.assertFalse(visit.odoo_listing_ready(wrong, stamp))

    def test_third_visit_open_and_back_uses_only_deliberate_controls_and_exact_phases(self):
        visit = self.visit
        stamp = '2026-04-20T08:30:45.123Z'
        original = visit.ObservedListing('123e4567-e89b-42d3-a456-426614174001', 'a' * 64)
        for failure, completed in ((None, 3), ('prepare', 0), ('editor', 1), ('return', 2)):
            with self.subTest(failure=failure):
                window, mark, blank = Mock(), Mock(), Mock()
                values = [None, check.CheckFailure('firefox-prepare-focus')] if failure == 'prepare' else [None] * 3
                if failure == 'return':
                    values[-1] = check.CheckFailure('firefox-listing-return')
                focus = Mock(side_effect=values)
                window.wait.side_effect = check.CheckFailure('firefox-original-editor') if failure == 'editor' else None
                marks = [call('firefox-prepare-focused'), call('firefox-original-editor-opened'), call('firefox-listing-returned')]
                with patch.dict(sys.modules, {'installed_inbox_window': SimpleNamespace(
                    LINKED=inbox_window.LINKED, linked_focus=focus), 'installed_first_fact': SimpleNamespace(empty_application=blank)}), \
                    patch.object(visit, 'linked_editor_ready', return_value=True) as ready:
                    if failure:
                        with self.assertRaises(check.CheckFailure):
                            visit.open_linked_application(window, stamp, original, mark)
                    else:
                        visit.open_linked_application(window, stamp, original, mark)
                self.assertEqual(mark.call_args_list, marks[:completed])
                self.assertEqual(window.key.call_args_list, [call('Shift+Tab', 'firefox-prepare-focus')] + (
                    [] if failure == 'prepare' else [call('Return', 'firefox-original-editor')]))
                if completed < 2:
                    blank.assert_not_called()
                    window.click.assert_not_called()
                else:
                    window.click.assert_called_once_with('Back to listing', 'firefox-listing-return')
                    window.disclose.assert_called_once_with('Original listing', 'firefox-original-editor')
                    blank.assert_called_once_with(window, visit.require, check_answers=True, reason='firefox-original-editor')
                    self.assertEqual(ready.call_args.args[1:3], (stamp, original.receipt_id))
                    self.assertEqual(ready.call_args.kwargs, {'opened': True})
                self.assertEqual(focus.call_args_list[:2], [call(window, 'Back ' + inbox_window.LINKED, 'firefox-prepare-focus'),
                    call(window, 'Prepare or reopen CV and letter', 'firefox-prepare-focus')])

    def test_no_implicit_retry_or_record_drift_after_a_lost_receipt(self):
        from installed_inbox_receipts import VerificationError
        with patch.object(self.visit, 'cold_listing', side_effect=VerificationError('private detail')) as cold:
            with self.assertRaisesRegex(check.CheckFailure, '^firefox-records$'):
                self.visit.verify_closed(self.workspace, (), 'instant')
            cold.assert_called_once()
        original = self.visit.ObservedListing('123e4567-e89b-42d3-a456-426614174001', 'a' * 64)
        for changed in (self.visit.ObservedListing(original.receipt_id, 'c' * 64),
                        self.visit.ObservedListing('123e4567-e89b-42d3-a456-426614174002', original.records_sha256)):
            with patch.object(self.visit, 'cold_listing', return_value=((), changed)):
                with self.assertRaisesRegex(check.CheckFailure, 'record-drift'):
                    self.visit.verify_closed(self.workspace, (), 'instant', linked=True, expected=original)
