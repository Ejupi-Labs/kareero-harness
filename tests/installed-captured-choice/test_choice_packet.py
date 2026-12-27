"""Offline AX projections and gesture-order controls for the captured packet."""

from contextlib import nullcontext
from dataclasses import replace
import unittest
from unittest.mock import Mock, call, patch

import choice_packet as packet
from installed_desktop_window import BUTTONS
from installed_inbox_check import CheckFailure
from installed_inbox_receipts import GOAL, TITLE
from test_choice_records import Posting, uid
from installed_inbox_receipts import Receipt


VIEWPORT = (0, 0, 960, 700)
FIRST = Receipt(Posting('2026-04-20T08:30:45.123Z'), uid(1), uid(2), uid(3))
SECOND = Receipt(Posting('2026-04-20T08:31:45.123Z'), uid(4), uid(5), uid(6))


def row(name, role='paragraph', *, y=10, focused=False, description='', text=''):
    states = {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE'}
    if focused:
        states.add('FOCUSED')
    return {'name': name, 'role': role, 'text': text, 'states': states, 'description': description,
            'rect': (10, y, 80, 20)}


def identity():
    return [row('Application packet', 'heading'), row(GOAL + ' · Browser'), row(TITLE, 'heading'),
            row('Captured ' + SECOND.observed_at), row('Receipt ' + SECOND.receipt_id)]


def agent_rows(version):
    phrase = (f'Choose a reviewed version for {TITLE}.' if version is None
              else f'Selected reviewed version {version} for {TITLE}.')
    reference = 'Reference ' + SECOND.receipt_id
    description = TITLE + ' From your browser ' + reference
    rows = [row('Check saved assessment', 'push button', description=description),
            row('Open listing assessment', 'push button', description=description),
            row(packet.AGENT_OPENER, 'push button', description=phrase + ' ' + reference), row(phrase)]
    return rows if version is None else [*rows, row('1 confirmed fact')]


def saved_rows(version=2, latest=True, label=True):
    rows = [*identity(), row(packet.saved_title(version, latest), 'heading'),
            row('Open saved version 2', 'push button')]
    if label:
        rows.append(row('Selected in Agent · Version 2', 'text'))
    return [*rows, row('Open saved version 1', 'push button')]


class ChoicePacketControls(unittest.TestCase):
    def test_direct_opener_uses_exact_packet_label_for_same_minute_namesakes(self):
        self.assertEqual(packet.direct_packet_opener(FIRST, SECOND),
                         f'Prepare or reopen CV and letter for {TITLE}, from your browser, Apr 20, 2026, 8:31 AM UTC')
        same_minute = replace(SECOND, posting=Posting('2026-04-20T08:30:55.123Z'))
        self.assertTrue(packet.direct_packet_opener(FIRST, same_minute).endswith(' · Reference ' + SECOND.receipt_id))
        self.assertFalse(packet.direct_packet_opener(FIRST, SECOND).startswith('Assess'))

    def test_selected_agent_state_binds_v2_to_the_original_receipt_and_opener(self):
        self.assertTrue(packet.selected(agent_rows(2), FIRST, SECOND))
        self.assertTrue(packet.agent_choice(agent_rows(None), FIRST, SECOND, None))
        self.assertFalse(packet.selected(agent_rows(1), FIRST, SECOND))
        for change in ('crossed', 'duplicate', 'warning', 'wrong-version', 'false-caption'):
            rows = agent_rows(2)
            if change == 'crossed':
                rows[2]['description'] = rows[2]['description'].replace(SECOND.receipt_id, FIRST.receipt_id)
            elif change == 'duplicate':
                rows.append(dict(rows[2]))
            elif change == 'warning':
                rows.append(row(packet.CHANGED_CHOICE, 'status bar'))
            elif change == 'wrong-version':
                rows.append(row(f'Selected reviewed version 1 for {TITLE}.'))
            else:
                rows[3]['name'] = 'Description only'
            with self.subTest(change=change):
                self.assertFalse(packet.selected(rows, FIRST, SECOND))

    def test_v2_history_marker_must_belong_to_v2_and_survive_opening(self):
        self.assertTrue(packet.selected_history(saved_rows()))
        self.assertFalse(packet.selected_history(saved_rows(label=False)))
        rows = saved_rows(label=False)
        rows.append(row('Selected in Agent · Version 2', 'text'))
        self.assertFalse(packet.selected_history(rows))
        window = Mock()
        window.wait.side_effect = [saved_rows(), rows]
        with self.assertRaisesRegex(CheckFailure, '^choice-packet-history$'):
            packet.open_version(window, 2, (2, 1), selected_version=True)
        window.click.assert_not_called()

    def test_merged_history_captions_must_agree_and_never_mark_another_row(self):
        time = '2026-04-20T08:44:00.123Z'
        merged = row(f'Latest · {time}Selected in Agent · Version 2', 'section-text')
        rows = saved_rows(label=False)
        rows.insert(-1, merged)
        self.assertTrue(packet.selected_history(rows))
        rows.insert(-1, row('Selected in Agent · Version 2', 'text'))
        self.assertTrue(packet.selected_history(rows))
        for index, value in (
            (0, f'Latest · {time}Selected in Agent · Version 2'),
            (len(rows), f'Saved · {time}Selected in Agent · Version 1'),
            (len(rows), f'Saved · {time}Selected in Agent · Version 2'),
            (-1, f'Latest · {time}Selected in Agent · Version 1'),
            (-1, f'Latest · {time}Selected in Agent · Version 2 Selected in Agent · Version 1'),
        ):
            with self.subTest(index=index, value=value):
                changed = rows.copy()
                changed.insert(index, row(value, 'section-text'))
                self.assertFalse(packet.selected_history(changed))

    def test_complete_ordered_documents_allow_no_crossed_or_duplicate_wording(self):
        rows = []
        for name, paragraphs in packet.document_spec(TITLE, packet.CURRENT_MOTIVATION):
            if name == 'Cover letter':
                rows.append(row('Version 2 · Latest saved', 'section-text'))
            rows.append(row(name, 'heading'))
            rows.extend(row(text, 'heading' if style == 'heading' else 'paragraph') for style, text in paragraphs)
        rows.append(row('Revise this version', 'push button'))
        self.assertEqual(len(packet.document_observation(rows, VIEWPORT, TITLE, packet.CURRENT_MOTIVATION)), 9)
        for changed in (
            rows[:3] + [dict(rows[2])] + rows[3:],
            [dict(item, name=packet.MOTIVATION) if item['name'] == packet.CURRENT_MOTIVATION else item for item in rows],
            rows[:1] + rows[2:],
            rows[:-1] + [row('Cover letter', 'heading')],
        ):
            with self.subTest(changed=changed), self.assertRaisesRegex(CheckFailure, '^choice-packet-documents$'):
                packet.document_observation(changed, VIEWPORT, TITLE, packet.CURRENT_MOTIVATION)
        rows[-5]['rect'] = (10, 800, 80, 20)
        self.assertEqual(len(packet.document_observation(rows, VIEWPORT, TITLE, packet.CURRENT_MOTIVATION)), 8)

    def test_receipt_identity_rejects_another_capture_with_the_same_title_and_url(self):
        self.assertTrue(packet.contains_identity(identity(), FIRST, SECOND))
        self.assertFalse(packet.contains_identity([*identity(), row(FIRST.receipt_id)], FIRST, SECOND))
        wrong = identity()
        wrong[-1]['name'] = 'Receipt ' + FIRST.receipt_id
        self.assertFalse(packet.contains_identity(wrong, FIRST, SECOND))

    def test_revision_requires_the_same_approved_fact_and_sends_only_one_use(self):
        window = Mock()
        window.client.return_value = VIEWPORT
        current = [*saved_rows(), row(packet.USE, 'push button', focused=True)]
        window.snapshot.return_value = current
        mark = Mock()

        def save(_, __, ___, version, motivation, emit, reviewed, saved):
            self.assertEqual((version, motivation), (2, packet.CURRENT_MOTIVATION))
            emit(reviewed)
            emit(saved)
            return 'second'

        with (patch.object(packet, 'form_observation') as form,
              patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version'),
              patch.object(packet, 'read_saved'), patch.object(packet, 'read_form') as values,
              patch.object(packet, 'review_and_save', side_effect=save)):
            form.return_value = nullcontext()
            result = packet.revise_and_choose(window, FIRST, SECOND, 'first', mark)
        self.assertEqual(result, 'second')
        self.assertEqual(values.call_args_list, [call(window, packet.MOTIVATION, approved=True),
                         call(window, packet.CURRENT_MOTIVATION, approved=False),
                         call(window, packet.CURRENT_MOTIVATION, approved=True)])
        self.assertEqual(window.type.call_args.args[:2], (packet.QUESTION, packet.CURRENT_MOTIVATION))
        window.toggle.assert_called_once_with(packet.APPROVE_MOTIVATION, 'capture-packet-approval')
        window.focus.assert_called_once_with(packet.USE, BUTTONS, 'choice-packet-use')
        window.key.assert_called_once_with('Return', 'choice-packet-use')
        self.assertEqual(mark.call_args_list, [call(step) for step in packet.REVISION_STEPS])

    def test_packet_use_refuses_stale_focus_without_a_key(self):
        window = Mock()
        window.client.return_value = VIEWPORT
        window.snapshot.return_value = [*saved_rows(), row(packet.USE, 'push button')]
        mark = Mock()
        with (patch.object(packet, 'form_observation') as form,
              patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version'),
              patch.object(packet, 'read_saved'), patch.object(packet, 'read_form'),
              patch.object(packet, 'review_and_save', return_value='second'),
              self.assertRaisesRegex(CheckFailure, '^choice-packet-use$')):
            form.return_value = nullcontext()
            packet.revise_and_choose(window, FIRST, SECOND, 'first', mark)
        window.key.assert_not_called()
        self.assertNotIn(call(packet.REVISION_STEPS[-1]), mark.call_args_list)

    def test_read_selected_after_settings_never_uses_or_mutates_the_packet_again(self):
        window = Mock()
        window.snapshot.side_effect = [saved_rows(), agent_rows(2)]
        mark = Mock()
        with (patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version') as opened,
              patch.object(packet, 'read_saved') as read, patch.object(packet, 'read_headings') as headings,
              patch.object(packet, 'linked_focus') as focused):
            packet.read_selected(window, FIRST, SECOND, 'second', mark)
        opened.assert_called_once_with(window, 2, (2, 1), selected_version=True)
        read.assert_called_once_with(window, FIRST, SECOND, 2, True, packet.CURRENT_MOTIVATION, expected_time='second')
        headings.assert_called_once_with(window, 2, True)
        self.assertEqual(window.click.call_args_list, [call(packet.AGENT_OPENER, 'choice-packet-open'),
                                                       call('Back to agent session', 'choice-packet-return')])
        focused.assert_called_once_with(window, packet.AGENT_OPENER, 'choice-packet-return')
        self.assertEqual(mark.call_args_list, [call(step) for step in packet.SELECTED_STEPS])

    def test_cold_direct_reads_v2_then_v1_and_does_not_save_or_select(self):
        window = Mock()
        window.snapshot.return_value = identity()
        mark = Mock()
        with (patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version') as opened,
              patch.object(packet, 'read_saved') as read, patch.object(packet, 'read_headings') as headings,
              patch.object(packet, 'linked_focus') as focused):
            packet.read_both(window, FIRST, SECOND, 'first', 'second', mark)
        self.assertEqual(opened.call_args_list, [call(window, 2, (2, 1)), call(window, 1, (2, 1))])
        self.assertEqual(read.call_args_list, [
            call(window, FIRST, SECOND, 2, True, packet.CURRENT_MOTIVATION, expected_time='second'),
            call(window, FIRST, SECOND, 1, False, packet.MOTIVATION, expected_time='first')])
        self.assertEqual(headings.call_args_list, [call(window, 2, True), call(window, 1, False)])
        opener = packet.direct_packet_opener(FIRST, SECOND)
        self.assertEqual(window.click.call_args_list,
                         [call(opener, 'choice-packet-open'), call('Back to listing', 'choice-packet-return')])
        focused.assert_called_once_with(window, opener, 'choice-packet-return')
        self.assertEqual(mark.call_args_list, [call(step) for step in packet.COLD_STEPS])


if __name__ == '__main__':
    unittest.main()
