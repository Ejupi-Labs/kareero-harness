"""Offline v1 recording, response binding and no-repeat controls."""

import unittest
from unittest.mock import patch

from choice_receiver import FIRST, SECOND, RecordedPair, inbox


class PairChecks(unittest.TestCase):
    def setUp(self):
        env = {'HOME': '/synthetic', 'XDG_DATA_HOME': '/synthetic/data', 'XDG_CONFIG_HOME': '/synthetic/config'}
        self.pair = RecordedPair('/synthetic/bin/kareero-listing-host', env)
        self.pair.ready = self.pair.started = True
        self.requests = []
        self.originals = {}
        self.pair.host._exchange = self.response

    def response(self, request):
        self.requests.append(request)
        index = len(self.requests) - 1
        self.assertIn(request['kind'], ('SUBMIT', 'STATUS'))
        if request['kind'] == 'SUBMIT':
            self.assertIn(index, (0, 3))
            self.originals[request['operationId']] = {
                'committedExchangeId': request['exchangeId'], 'commitReceiptId': self.pair.host.fresh()}
            reply = self.pair.host._correlation(request, 'SUBMIT_RESULT', 'COMMITTED')
        else:
            reply = self.pair.host._correlation(request, 'STATUS_RESULT', 'RECORDED_FOR_THIS_SEND')
            reply['currentSlot'] = {'state': 'MATCHING_CURRENT' if index % 3 == 1 else 'EMPTY',
                                    'checkedAt': '2026-04-20T08:32:45Z'}
        return reply | self.originals[request['operationId']]

    def linked(self, recording):
        receipt = self.pair.admit(recording)
        self.pair.check(receipt, 'MATCHING_CURRENT')
        self.pair.check(receipt, 'EMPTY')
        return receipt

    def test_only_two_original_submissions_and_four_status_exchanges(self):
        first, second = self.linked(FIRST), self.linked(SECOND)
        checks = self.pair.finished(first, second)
        self.assertEqual([x.operation_id for x in checks], [first.operation_id] * 2 + [second.operation_id] * 2)
        self.assertEqual([x['kind'] for x in self.requests], ['SUBMIT', 'STATUS', 'STATUS'] * 2)
        self.assertEqual(len({x['exchangeId'] for x in self.requests}), 6)
        self.assertEqual(first.title, second.title)
        self.assertEqual(first.url, second.url)
        self.assertNotEqual(first.digest, second.digest)
        self.assertNotEqual(first.vacancy_id, second.vacancy_id)
        self.assertEqual(self.requests[0]['payload']['schemaVersion'], 1)
        self.assertEqual(self.requests[3]['payload']['source']['kind'], 'odoo-recruitment')
        with self.assertRaises(inbox.VerificationError):
            self.pair.admit(SECOND)
        with self.assertRaises(inbox.VerificationError):
            self.pair.finished(second, first)
        self.assertEqual(len(self.requests), 6)

    def test_no_out_of_order_or_unqualified_dispatch(self):
        with self.assertRaises(inbox.VerificationError):
            self.pair.admit(SECOND)
        self.pair.ready = False
        with self.assertRaises(inbox.VerificationError):
            self.pair.admit(FIRST)
        self.assertEqual(self.requests, [])

    def test_a_lost_reply_is_never_retried_or_treated_as_accepted(self):
        with patch.object(self.pair.host, '_exchange', side_effect=inbox.VerificationError('lost')) as exchange:
            for recording in (FIRST, FIRST, SECOND):
                with self.assertRaises(inbox.VerificationError):
                    self.pair.admit(recording)
            self.assertEqual(exchange.call_count, 1)

    def test_wrong_receipt_cannot_complete_or_repeat_the_original_check(self):
        first = self.pair.admit(FIRST)
        def foreign(request):
            return self.response(request) | {'commitReceiptId': self.pair.host.fresh()}
        self.pair.host._exchange = foreign
        for slot in ('MATCHING_CURRENT', 'MATCHING_CURRENT', 'EMPTY'):
            with self.assertRaises(inbox.VerificationError):
                self.pair.check(first, slot)
        self.assertEqual(len(self.requests), 2)
        self.assertFalse(self.pair.statuses)

    def test_wrong_slot_is_not_sent(self):
        first = self.pair.admit(FIRST)
        with self.assertRaises(inbox.VerificationError):
            self.pair.check(first, 'EMPTY')
        self.assertEqual(len(self.requests), 1)


if __name__ == '__main__':
    unittest.main()
