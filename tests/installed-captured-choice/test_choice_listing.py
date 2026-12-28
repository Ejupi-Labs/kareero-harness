"""Inert tests for Odoo listing reference and exact receipt selection."""

import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

import choice_listing as subject


def receipt(identifier, when):
    return SimpleNamespace(title='Synthetic role', posting_id='1', url='https://example.invalid/jobs/1',
                           observed_at=when, receipt_id=identifier, operation_id='operation-' + identifier,
                           digest='digest-' + identifier)


class ListingTests(unittest.TestCase):
    def test_shared_url_and_posting_are_not_foreign_identity(self):
        a, b = receipt('11111111-1111-4111-8111-111111111111', '2026-04-20T08:30:45Z'), receipt('22222222-2222-4222-8222-222222222222', '2026-04-20T08:30:46Z')
        row = {'role': 'text', 'states': {'VISIBLE'}, 'name': a.url, 'text': 'Job 1', 'description': ''}
        self.assertFalse(subject.foreign_receipt_visible([row], b))
        row['text'] = b.digest
        self.assertTrue(subject.foreign_receipt_visible([row], b))
        self.assertEqual(subject.direct_action(a, b),
                         'Assess for this goal for Synthetic role, from your browser, Apr 20, 2026, 8:30 AM UTC · Reference 11111111-1111-4111-8111-111111111111')
        b.observed_at = '2026-04-20T08:31:46Z'
        self.assertNotIn('Reference', subject.direct_action(a, b))

    def test_selected_reference_requires_exact_original_and_both_actions(self):
        a, b = receipt('11111111-1111-4111-8111-111111111111', '2026-04-20T08:30:45Z'), receipt('22222222-2222-4222-8222-222222222222', '2026-04-20T08:30:46Z')
        def control(name, reference):
            return {'role': 'button', 'name': name, 'text': '',
                    'states': {'VISIBLE', 'ENABLED', 'SENSITIVE'},
                    'description': 'Synthetic role From your browser Reference ' + reference}
        rows = [control('Check saved assessment', b.receipt_id), control('Open listing assessment', b.receipt_id)]
        self.assertTrue(subject.selected_reference(rows, b, a))
        rows[1]['description'] += ' Reference ' + a.receipt_id
        self.assertFalse(subject.selected_reference(rows, b, a))
        self.assertFalse(subject.selected_reference(rows[:1], b, a))

    def test_one_admission_and_two_fixed_status_checks(self):
        a = receipt('11111111-1111-4111-8111-111111111111', '2026-04-20T08:30:45Z')
        receiver = Mock(); receiver.admit.return_value = a
        window = Mock(); window.focus.return_value = {'selected': [subject.GOAL]}
        window.wait.return_value = []
        with patch.object(subject, 'destination_matches', return_value=True), \
             patch.object(subject, 'link_description', return_value=True), \
             patch.object(subject, 'confirmed_link', return_value=True):
            self.assertIs(subject.deliver_and_link(window, receiver, object()), a)
        self.assertEqual([call.args[1] for call in receiver.check.call_args_list], ['MATCHING_CURRENT', 'EMPTY'])
        receiver.admit.assert_called_once()
        self.assertEqual(sum(call.args[0] == 'Return' for call in window.key.call_args_list), 1)


if __name__ == '__main__':
    unittest.main()
