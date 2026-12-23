"""Admit only the complete observed toolbar transfer and four desktop visits."""

import copy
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
                           recordsSha256='b' * 64)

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
