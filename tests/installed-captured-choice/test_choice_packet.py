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


FIRST_AT = '2026-04-20T08:40:00.123Z'
SECOND_AT = '2026-04-20T08:44:00.123Z'
TIMES = (SECOND_AT, FIRST_AT)
MARKER_FAILURE = r'^' + packet.HISTORY_MARKER + r'(?:-(?:parent|placement|version|visible|repeated|absence))?$'


def saved_rows(version=2, latest=True, selected=2, *, heading=True):
    rows = identity()
    if heading:
        rows.append(row(packet.saved_title(version, latest), 'heading'))
    for number, date in ((2, 'Latest · ' + SECOND_AT), (1, 'Saved · ' + FIRST_AT)):
        label = f'Selected in Agent · Version {number}' if selected == number else ''
        rows.append(row(f'Open saved version {number}', 'push button', focused=number == 2,
                        description=' '.join(part for part in (date, label) if part)))
        rows.append(row(date, 'section-text'))
        if label:
            rows.append(row(label, 'text'))
    return rows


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

    def test_history_checks_both_exact_dates_and_unmarked_direct_actions(self):
        for selected in (None, 1, 2):
            with self.subTest(selected=selected):
                packet.verify_history(saved_rows(selected=selected), (2, 1), TIMES, selected_version=selected)
        rows = saved_rows(selected=None)
        latest = next(item for item in rows if item['name'] == 'Open saved version 2')
        latest_pos = next(index for index, item in enumerate(rows) if item is latest)
        for changed in (
            {**latest, 'description': 'Latest · ' + FIRST_AT},
            {**latest, 'description': SECOND_AT},
            {**latest, 'description': 'Latest · ' + SECOND_AT + ' ' + FIRST_AT},
            {**latest, 'description': 'Latest · ' + SECOND_AT + ' extra text'},
            {**latest, 'description': 'Latest · ' + SECOND_AT + ' Latest · ' + FIRST_AT},
        ):
            with self.subTest(description=changed['description']), self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
                packet.verify_history([*rows[:latest_pos], changed, *rows[latest_pos + 1:]], (2, 1), TIMES)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_CONTROLS + '$'):
            packet.verify_history([*rows, dict(latest)], (2, 1), TIMES)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
            packet.verify_history(rows, (2, 1), (SECOND_AT, SECOND_AT))

    def test_merged_history_captions_and_double_native_descriptions_must_agree(self):
        date = 'Latest · ' + SECOND_AT
        marker = 'Selected in Agent · Version 2'
        rows = saved_rows()
        latest = next(index for index, item in enumerate(rows) if item['name'] == 'Open saved version 2')
        first = next(index for index, item in enumerate(rows) if item['name'] == 'Open saved version 1')
        rows[latest]['description'] += f' {date} {SECOND_AT} {marker}'
        packet.verify_history(rows, (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
            packet.verify_history([*rows[:latest + 1], row('Unrelated content'), *rows[latest + 1:]],
                                  (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
            packet.verify_history([*rows[:latest + 1], row(FIRST_AT, 'text'), *rows[latest + 1:]],
                                  (2, 1), TIMES, selected_version=2)
        aggregate = row(f'Open saved version 2 {date}{marker}', 'list item')
        caption = row(date + marker, 'section-text')
        packet.verify_history([*rows[:latest], aggregate, rows[latest], caption, *rows[latest + 1:]],
                              (2, 1), TIMES, selected_version=2)
        for index, carrier in (
            (0, row(date + marker, 'section-text')),
            (first, row('Saved · ' + FIRST_AT + 'Selected in Agent · Version 1', 'list item')),
            (len(rows), row('Saved · ' + FIRST_AT + marker, 'section-text')),
            (latest + 1, row(date + 'Selected in Agent · Version 1', 'section-text')),
            (latest + 1, row(date + marker + ' Selected in Agent · Version 1', 'section-text')),
            (latest + 1, row(date + 'Selected in Agent', 'section-text')),
            (latest + 1, row(marker, 'text')),
            (latest, row('Latest · ' + FIRST_AT + marker, 'list item')),
        ):
            with self.subTest(index=index, carrier=carrier['name']), self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
                packet.verify_history([*rows[:index], carrier, *rows[index:]], (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
            packet.verify_history([*rows[:latest], aggregate, rows[latest], rows[latest + 1], *rows[first:]],
                                  (2, 1), TIMES, selected_version=2)
        older = saved_rows(selected=1)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_SELECTION + '$'):
            packet.verify_history(older, (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_SELECTION + '$'):
            packet.verify_history(rows, (2, 1), TIMES)
        rows[latest]['description'] = date + ' Selected in Agent · Version 1'
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_SELECTION + '$'):
            packet.verify_history(rows, (2, 1), TIMES, selected_version=2)

    def test_repeated_marker_needs_matching_measured_distinct_projections(self):
        rows = saved_rows()
        marker = next(i for i, item in enumerate(rows) if item['name'] == 'Selected in Agent · Version 2')
        other = row('Selected in Agent · Version 2', 'section-text')
        packet.verify_history([*rows[:marker], other, *rows[marker:]], (2, 1), TIMES, selected_version=2)
        for changed in (dict(other, role='text'), dict(other, rect=(11, 10, 80, 20)),
                        dict(other, rect=None), dict(other, rect=(10, 10, 0, 20)),
                        dict(other, rect=(True, 10, 80, 20))):
            with self.subTest(changed=changed), self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
                packet.verify_history([*rows[:marker], changed, *rows[marker:]], (2, 1), TIMES, selected_version=2)
        date = 'Latest · ' + SECOND_AT
        caption = row(date + 'Selected in Agent · Version 2', 'section-text')
        caption['rect'] = None
        with self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
            packet.verify_history([*rows[:marker], caption, *rows[marker:]], (2, 1), TIMES, selected_version=2)

    def test_empty_caption_cannot_stand_in_for_the_date_or_add_a_third_marker(self):
        rows = saved_rows()
        date = next(i for i, item in enumerate(rows) if item['name'] == 'Latest · ' + SECOND_AT)
        marker = next(i for i, item in enumerate(rows) if item['name'] == 'Selected in Agent · Version 2')
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
            packet.verify_history([*rows[:date], row('', 'section-text'), *rows[date + 1:]],
                                  (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.MARKER_REPEATED + '$'):
            packet.verify_history([*rows[:marker], dict(rows[marker], role='label'),
                                   dict(rows[marker], role='static'), *rows[marker:]],
                                  (2, 1), TIMES, selected_version=2)

    def test_object_positions_do_not_replace_the_visible_date_or_marker(self):
        rows = saved_rows()
        button = next(i for i, item in enumerate(rows) if item['name'] == 'Open saved version 2')
        marker = next(i for i, item in enumerate(rows) if item['name'] == 'Selected in Agent · Version 2')
        parent = row('\ufffcLatest · ' + SECOND_AT + '\ufffc', 'list item')
        packet.verify_history([*rows[:button], parent, *rows[button:]], (2, 1), TIMES, selected_version=2)
        caption = row('Latest · ' + SECOND_AT + '\ufffc', 'section-text')
        packet.verify_history([*rows[:marker], caption, *rows[marker:]], (2, 1), TIMES, selected_version=2)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.MARKER_ABSENCE + '$'):
            packet.verify_history([*rows[:button], parent, *rows[button:marker], *rows[marker + 1:]],
                                  (2, 1), TIMES, selected_version=2)
        parent['name'] = 'Unexpected \ufffcSelected in Agent · Version 2'
        with self.assertRaisesRegex(CheckFailure, '^' + packet.MARKER_PARENT + '$'):
            packet.verify_history([*rows[:button], parent, *rows[button:]], (2, 1), TIMES, selected_version=2)

    def test_each_button_requires_its_own_independently_visible_date(self):
        for selected in (None, 2):
            for date in ('Latest · ' + SECOND_AT, 'Saved · ' + FIRST_AT):
                with self.subTest(selected=selected, date=date):
                    rows = saved_rows(selected=selected)
                    caption = next(node for node in rows if node['name'] == date)
                    caption['states'].remove('SHOWING')
                    packet.verify_history(rows, (2, 1), TIMES, selected_version=selected)
                    caption['states'].remove('VISIBLE')
                    with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
                        packet.verify_history(rows, (2, 1), TIMES, selected_version=selected)

    def test_unmarked_list_item_and_marker_carrier_cannot_hide_crossed_or_extra_text(self):
        rows = saved_rows()
        earlier = next(index for index, node in enumerate(rows) if node['name'] == 'Open saved version 1')
        own_date = 'Saved · ' + FIRST_AT
        own = row(own_date, 'list item', text='Open saved version 1 ' + own_date)
        packet.verify_history([*rows[:earlier], own, *rows[earlier:]], (2, 1), TIMES, selected_version=2)
        for crossed in (row('Saved · ' + SECOND_AT, 'list item'),
                        dict(own, text='Open saved version 1 Saved · ' + SECOND_AT),
                        dict(own, text='Unexpected wording')):
            with self.subTest(crossed=crossed), self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_DATE + '$'):
                packet.verify_history([*rows[:earlier], crossed, *rows[earlier:]], (2, 1), TIMES, selected_version=2)
        marker = next(node for node in rows if node['name'] == 'Selected in Agent · Version 2')
        marker['text'] = 'Latest · ' + SECOND_AT
        packet.verify_history(rows, (2, 1), TIMES, selected_version=2)
        for crossed in ('Latest · ' + FIRST_AT, 'Unrelated wording'):
            with self.subTest(crossed=crossed), self.assertRaisesRegex(CheckFailure, MARKER_FAILURE):
                marker['text'] = crossed
                packet.verify_history(rows, (2, 1), TIMES, selected_version=2)

    def test_opening_requires_exact_focus_and_rechecks_after_one_return(self):
        before = saved_rows(heading=False)
        after = saved_rows()
        window = Mock()
        window.client.return_value = VIEWPORT
        window.snapshot.return_value = before
        def wait(predicate, reason):
            data = before if reason == packet.HISTORY_CONTROLS else after
            if not predicate(data):
                raise CheckFailure(reason)
            return data
        window.wait.side_effect = wait
        packet.open_version(window, 2, (2, 1), TIMES, selected_version=2)
        window.key.assert_called_once_with('Return', packet.HISTORY_CONTROLS)
        window.key.reset_mock()

        after[:] = saved_rows(selected=1)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_SELECTION + '$'):
            packet.open_version(window, 2, (2, 1), TIMES, selected_version=2)
        window.key.assert_called_once_with('Return', packet.HISTORY_CONTROLS)
        window.key.reset_mock()
        after[:] = saved_rows(heading=False)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_OPENED + '$'):
            packet.open_version(window, 2, (2, 1), TIMES, selected_version=2)
        window.key.assert_called_once_with('Return', packet.HISTORY_CONTROLS)
        window.key.reset_mock()
        window.snapshot.return_value = saved_rows(selected=None, heading=False)
        with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_SELECTION + '$'):
            packet.open_version(window, 2, (2, 1), TIMES, selected_version=2)
        window.key.assert_not_called()

    def test_first_indexed_bridge_refusal_prevents_activation(self):
        from choice_owners import BRIDGE_FAILURES, OWNER_IDENTITY, OwnerFailure

        before = saved_rows(heading=False)
        for reason in (*BRIDGE_FAILURES, OWNER_IDENTITY):
            with self.subTest(reason=reason):
                window = Mock()
                window.wait.return_value = before
                with patch.object(packet, 'verify_indexed_history', side_effect=OwnerFailure(reason)) as indexed:
                    with self.assertRaisesRegex(CheckFailure, '^' + reason + '$'):
                        packet.open_version(window, 2, (2, 1), TIMES, selected_version=2, indexed_restore=True)
                    indexed.assert_called_once_with(window, TIMES)
                window.key.assert_not_called()
                window.snapshot.assert_not_called()

    def test_a_focus_change_during_the_indexed_read_cancels_return(self):
        before = saved_rows(heading=False)
        moved = saved_rows(heading=False)
        for version in (2, 1):
            action, = packet.controls(moved, f'Open saved version {version}', packet.BUTTONS)
            action['states'] = set(action['states']) - {'FOCUSED'}
            if version == 1:
                action['states'].add('FOCUSED')
        window = Mock()
        window.client.return_value = VIEWPORT
        window.wait.return_value = before
        window.snapshot.return_value = before

        def move_focus(owner, times):
            owner.focus.assert_called_once_with('Open saved version 2', packet.BUTTONS, packet.HISTORY_CONTROLS)
            owner.snapshot.return_value = moved

        with patch.object(packet, 'verify_indexed_history', side_effect=move_focus) as indexed:
            with self.assertRaisesRegex(CheckFailure, '^' + packet.HISTORY_CONTROLS + '$'):
                packet.open_version(window, 2, (2, 1), TIMES, selected_version=2, indexed_restore=True)
            indexed.assert_called_once_with(window, TIMES)
        window.key.assert_not_called()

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
        original = [row('Open saved version 1', 'push button', description='Latest · ' + FIRST_AT),
                    row('Latest · ' + FIRST_AT, 'section-text')]
        current = [*saved_rows(selected=None), row(packet.USE, 'push button', focused=True)]
        window.snapshot.side_effect = [original, current]
        mark = Mock()

        def save(_, __, ___, version, motivation, emit, reviewed, saved):
            self.assertEqual((version, motivation), (2, packet.CURRENT_MOTIVATION))
            emit(reviewed)
            emit(saved)
            return SECOND_AT

        with (patch.object(packet, 'form_observation') as form,
              patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version'),
              patch.object(packet, 'read_saved'), patch.object(packet, 'read_form') as values,
              patch.object(packet, 'review_and_save', side_effect=save)):
            form.return_value = nullcontext()
            result = packet.revise_and_choose(window, FIRST, SECOND, FIRST_AT, mark)
        self.assertEqual(result, SECOND_AT)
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
        window.snapshot.side_effect = [
            [row('Open saved version 1', 'push button', description='Latest · ' + FIRST_AT),
             row('Latest · ' + FIRST_AT, 'section-text')],
            [*saved_rows(selected=None), row(packet.USE, 'push button')],
        ]
        mark = Mock()
        with (patch.object(packet, 'form_observation') as form,
              patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version'),
              patch.object(packet, 'read_saved'), patch.object(packet, 'read_form'),
              patch.object(packet, 'review_and_save', return_value=SECOND_AT),
              self.assertRaisesRegex(CheckFailure, '^choice-packet-use$')):
            form.return_value = nullcontext()
            packet.revise_and_choose(window, FIRST, SECOND, FIRST_AT, mark)
        window.key.assert_not_called()
        self.assertNotIn(call(packet.REVISION_STEPS[-1]), mark.call_args_list)

    def test_read_selected_after_settings_never_uses_or_mutates_the_packet_again(self):
        window = Mock()
        window.snapshot.side_effect = [saved_rows(), agent_rows(2)]
        mark = Mock()
        with (patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version') as opened,
              patch.object(packet, 'read_saved') as read, patch.object(packet, 'read_headings') as headings,
              patch.object(packet, 'linked_focus') as focused):
            packet.read_selected(window, FIRST, SECOND, FIRST_AT, SECOND_AT, mark)
        opened.assert_called_once_with(window, 2, (2, 1), TIMES, selected_version=2, indexed_restore=True)
        read.assert_called_once_with(window, FIRST, SECOND, 2, True, packet.CURRENT_MOTIVATION, expected_time=SECOND_AT)
        headings.assert_called_once_with(window, 2, True)
        self.assertEqual(window.click.call_args_list, [call(packet.AGENT_OPENER, 'choice-packet-open'),
                                                       call('Back to agent session', 'choice-packet-return')])
        focused.assert_called_once_with(window, packet.AGENT_OPENER, 'choice-packet-return')
        self.assertEqual(mark.call_args_list, [call(step) for step in packet.SELECTED_STEPS])

    def test_cold_direct_reads_v2_then_v1_and_does_not_save_or_select(self):
        window = Mock()
        window.snapshot.side_effect = [saved_rows(selected=None), saved_rows(version=1, latest=False, selected=None)]
        mark = Mock()
        with (patch.object(packet, 'packet_identity'), patch.object(packet, 'open_version') as opened,
              patch.object(packet, 'read_saved') as read, patch.object(packet, 'read_headings') as headings,
              patch.object(packet, 'linked_focus') as focused):
            packet.read_both(window, FIRST, SECOND, FIRST_AT, SECOND_AT, mark)
        self.assertEqual(opened.call_args_list, [call(window, 2, (2, 1), TIMES), call(window, 1, (2, 1), TIMES)])
        self.assertEqual(read.call_args_list, [
            call(window, FIRST, SECOND, 2, True, packet.CURRENT_MOTIVATION, expected_time=SECOND_AT),
            call(window, FIRST, SECOND, 1, False, packet.MOTIVATION, expected_time=FIRST_AT)])
        self.assertEqual(headings.call_args_list, [call(window, 2, True), call(window, 1, False)])
        opener = packet.direct_packet_opener(FIRST, SECOND)
        self.assertEqual(window.click.call_args_list,
                         [call(opener, 'choice-packet-open'), call('Back to listing', 'choice-packet-return')])
        focused.assert_called_once_with(window, opener, 'choice-packet-return')
        self.assertEqual(mark.call_args_list, [call(step) for step in packet.COLD_STEPS])


if __name__ == '__main__':
    unittest.main()
