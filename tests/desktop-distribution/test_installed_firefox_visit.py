"""Admit only the complete observed toolbar transfer and four desktop visits."""

import copy
import json
from pathlib import Path
import tempfile
from unittest.mock import patch
import unittest

import installed_inbox_check as check
from test_installed_firefox_assets import expected_pins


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
        self.assertEqual(self.result['schema'], 'installed-firefox-listing-v1')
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

    def test_no_implicit_retry_or_record_drift_after_a_lost_receipt(self):
        from installed_inbox_receipts import VerificationError
        with patch.object(self.visit, 'cold_listing', side_effect=VerificationError('private detail')) as cold:
            with self.assertRaisesRegex(check.CheckFailure, '^firefox-records$'):
                self.visit.verify_closed(self.workspace, (), 'instant')
            cold.assert_called_once()
        with patch.object(self.visit, 'cold_listing', return_value=((), 'c' * 64)):
            with self.assertRaisesRegex(check.CheckFailure, 'record-drift'):
                self.visit.verify_closed(self.workspace, (), 'instant', linked=True, expected='a' * 64)
