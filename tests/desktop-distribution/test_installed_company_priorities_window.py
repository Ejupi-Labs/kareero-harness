"""Controls for the exact installed company priorities observation."""

import sys
import unittest
from contextlib import nullcontext
from itertools import chain, repeat
from types import SimpleNamespace
from unittest.mock import Mock, call, patch

import installed_company_priorities_window as journey


def row(path, role, name='', *, identity=None, text='', states=None, selected=None):
    return {'path': path, 'identity': identity or object(), 'role': role, 'name': name, 'text': text,
            'states': set(states or {'VISIBLE', 'SHOWING'}), 'selected': set(selected or ())}


def facts(path, rows):
    return [row((*path, index), 'description term' if index % 2 == 0 else 'description value', name)
            for index, name in enumerate(value for pair in rows for value in pair)]


class FirstWordingHandoff(unittest.TestCase):
    def setUp(self):
        self.app = Mock()
        self.driver = journey.KeyboardJourney(self.app)
        self.focus = journey.WINDOW_FOCUS
        self.ready = journey.draft.ENABLED | {'SHOWING'}
        panel_path = (0, 0, 0)
        self.panel = row(panel_path, 'landmark', journey.PRIORITIES)
        panel_heading = row((*panel_path, 0), 'heading', journey.PRIORITIES)
        self.driver.anchor = (journey._binding(self.panel), journey._binding(panel_heading))
        self.base = [
            row((0,), 'application'), row((0, 0), 'frame'), self.panel, panel_heading,
            row((*panel_path, 1), 'paragraph', journey.draft.GOAL),
            row((*panel_path, 2), 'paragraph', journey.draft.company_heading(journey.draft.ORIGINAL)),
            row((*panel_path, 3), 'paragraph', journey.ORIGINAL_URL),
            row((*panel_path, 4), 'paragraph', 'Saved on this device · 2026-03-04 10:00 UTC'),
        ]
        section = (*panel_path, 5)
        self.current = [*self.base, row(section, 'section'), row((*section, 0), 'heading', journey.CURRENT)]
        self.opener = row((*section, 1), 'push button', 'Set priorities', states=self.ready | self.focus)
        self.current.append(self.opener)
        self.form = row(section, 'form', 'Set priorities')
        self.heading = row((*section, 0), 'heading', 'Set priorities',
                           states={'VISIBLE', 'SHOWING'} | self.focus)
        self.group = row((*section, 1), 'panel', 'Priority 1')
        self.field = row((*section, 1, 0), 'entry', 'Priority 1 wording',
                         states=self.ready | {'EDITABLE', 'FOCUSABLE'})
        self.editor = [*self.base, self.form, self.heading, self.group]
        self.arrived = [*self.editor, self.field]
        self.focused = [*self.base, self.form,
                        dict(self.heading, states=self.heading['states'] - {'FOCUSED'}),
                        self.group, dict(self.field, states=self.field['states'] | self.focus)]

    def exercise(self, frames, *, suffix=None, values=('', journey.GENERAL), failed_input=False,
                 expected_reads=None, tabs=0, typed=0):
        stream = chain(frames, repeat(frames[-1]))
        ticks = [0.0]
        events = []

        def snapshot(app, *, visit=None, surface=None):
            self.assertIs(app, self.app)
            self.assertIsNone(visit)
            self.assertIsNone(surface)
            events.append('observe')
            return next(stream)

        def key(value):
            events.append(value)

        def advance(seconds):
            ticks[0] += seconds

        self.app.key.side_effect = key
        raw = Mock(side_effect=chain(values, repeat(values[-1])))
        command = Mock(side_effect=journey.CheckFailure('private input detail') if failed_input else None)
        desktop = SimpleNamespace(input_command=command)
        expected = 'company-priorities-priority-criteria-reviewed-first-wording-' + (suffix or '')
        refusal = self.assertRaisesRegex(journey.CheckFailure, '^' + expected + '$') if suffix else nullcontext()
        with (patch.dict(sys.modules, installed_applicant_window=desktop),
              patch.object(journey.draft, 'snapshot', side_effect=snapshot),
              patch.object(journey.draft, 'keyboard'),
              patch.object(journey.draft, 'raw_note_value', raw),
              patch.object(journey.time, 'monotonic', side_effect=lambda: ticks[0]),
              patch.object(journey.time, 'sleep', side_effect=advance),
              refusal):
            self.driver.fill_first_wording(self.opener, journey.GENERAL)

        self.assertEqual(self.app.key.call_args_list, [call('Tab')] * tabs)
        if expected_reads is not None:
            self.assertEqual(events.count('observe'), expected_reads)
        self.assertEqual(command.call_count, typed)
        if typed:
            self.assertEqual(command.call_args.args,
                             ('xdotool', 'type', '--clearmodifiers', journey.GENERAL))
            self.assertTrue(all(call.args[1] == self.field['identity'] for call in raw.call_args_list))

    def test_exact_old_view_and_heading_only_frames_wait_passively_before_the_one_tab(self):
        self.exercise([self.current, self.editor, self.arrived, self.arrived, self.focused, self.focused, self.focused],
                      expected_reads=7, tabs=1, typed=1)

    def test_direct_editor_arrival_starts_from_the_heading_and_types_only_once(self):
        self.exercise([self.arrived, self.focused, self.focused, self.focused],
                      expected_reads=4, tabs=1, typed=1)

    def test_unavailable_handoff_times_out_without_input(self):
        for frame, refusal in ((self.current, 'old-view'), (self.editor, 'target')):
            with self.subTest(refusal=refusal):
                self.exercise([frame], suffix=refusal)

    def test_crossed_ambiguous_or_regressed_frames_fail_before_keyboard_input(self):
        competing = row((*self.group['path'], 1), 'entry', 'Unexpected wording', states=self.field['states'])
        duplicate = dict(self.field, path=(*self.group['path'], 1), identity=object())
        disabled = dict(self.field, states=self.field['states'] - {'ENABLED'})
        replaced_panel = [dict(item, identity=object()) if item is self.panel else item for item in self.arrived]
        old_replaced = [*self.current[:-1], dict(self.opener, identity=object())]
        owner_conflict = [*self.arrived, row((0, 1), 'push button', 'Other focus', states=self.ready | self.focus)]
        for frames, refusal in (
            ([old_replaced], 'old-view'), ([replaced_panel], 'editor'),
            ([self.arrived + self.current[-2:]], 'editor'), ([self.editor, self.current], 'old-view'),
            ([self.editor + [competing]], 'target'), ([self.arrived + [duplicate]], 'target'),
            ([self.editor + [disabled]], 'target'),
            ([self.focused], 'focus'), ([owner_conflict], 'focus'),
        ):
            with self.subTest(refusal=refusal, observations=len(frames)):
                self.exercise(frames, suffix=refusal, expected_reads=len(frames))

    def test_bound_wording_refuses_changes_before_or_after_the_single_input(self):
        replaced = [*self.focused[:-1], dict(self.focused[-1], identity=object())]
        readonly = [*self.focused[:-1], dict(self.focused[-1], states=self.focused[-1]['states'] - {'EDITABLE'})]
        unrelated = [*self.focused[:-1], dict(self.focused[-1], states=self.field['states']),
                     row((0, 1), 'push button', 'Other focus', states=self.ready | self.focus)]
        for frames, refusal, values, failed_input, typed in (
            ([self.arrived, replaced], 'target', ('',), False, 0),
            ([self.arrived, readonly], 'editable', ('',), False, 0),
            ([self.arrived, unrelated], 'focus', ('',), False, 0),
            ([self.arrived, self.focused, replaced], 'target', ('',), False, 0),
            ([self.arrived, self.focused, unrelated], 'focus', ('',), False, 0),
            ([self.arrived, self.focused, readonly], 'editable', ('',), False, 0),
            ([self.arrived, self.focused, self.focused], 'value', ('Already written',), False, 0),
            ([self.arrived, self.focused, self.focused], 'input', ('',), True, 1),
            ([self.arrived, self.focused, self.focused, replaced], 'readback', ('',), False, 1),
        ):
            with self.subTest(refusal=refusal):
                self.app.reset_mock()
                self.exercise(frames, suffix=refusal, values=values, failed_input=failed_input,
                              expected_reads=len(frames), tabs=1, typed=typed)


class InstalledCompanyPrioritiesControls(unittest.TestCase):
    def test_exact_native_select_requires_the_original_ordered_options_and_selected_value(self):
        menu = row((2, 1), 'list box', 'Importance 1',
                   states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSED'},
                   selected={'2 · Important'})
        labels = ('1 · Useful', '2 · Important', '3 · Essential to investigate')
        choices = [row((2, 1, index), 'list item', label) for index, label in enumerate(labels)]
        choices[1]['states'].add('SELECTED')
        tree = [menu, *choices]
        proof = journey.selection_inventory(tree, menu, labels, '2 · Important')
        self.assertEqual(proof, tuple((item['path'], item['identity'], item['name']) for item in choices))
        for changed in (
            [menu, *choices, row((2, 1, 3), 'list item', '4 · Replacement')],
            [menu, choices[0], choices[2], choices[1]],
            [menu, choices[0], dict(choices[1], states={'VISIBLE'}), choices[2]],
            [dict(menu, selected={'3 · Essential to investigate'}), *choices],
            [dict(menu, selected=set()), *choices],
            [menu, choices[0], dict(choices[1], name='Important'), choices[2]],
        ):
            with self.subTest(changed=changed), self.assertRaises(journey.CheckFailure):
                journey.selection_inventory(changed, changed[0], labels, '2 · Important')

    def test_the_original_citation_is_read_as_a_scoped_literal_passage_and_dated_pair(self):
        scope = (4, 1)
        fields = (
            ('Attribution', 'Saved official observation'),
            ('Source description', 'Alder Works'),
            ('Source type', 'Official company evidence'),
            ('Citation', journey.ORIGINAL_URL),
            ('Consulted on', journey.ORIGINAL_DATE),
            ('Published on', 'Publication date unavailable'),
            ('Scope', 'General'),
        )
        quote = row((*scope, 1), 'blockquote', text=journey.OFFICIAL_QUOTE)
        inventory = [row(scope, 'section'), quote, row((*scope, 2), 'description list'),
                     *facts((*scope, 2), fields)]
        self.assertTrue(journey.official_passage(inventory))
        for wrong in (
            [item for item in inventory if item is not quote],
            [dict(item, text='Send your CV to jobs@alder.example.') if item is quote else item for item in inventory],
            [dict(item, name=journey.PEER_URL) if item['name'] == journey.ORIGINAL_URL else item for item in inventory],
            [dict(item, name='2023-11-15') if item['name'] == journey.ORIGINAL_DATE else item for item in inventory],
            [dict(item, name='Platform (team)') if item['name'] == 'General' else item for item in inventory],
            [*inventory, *facts((*scope, 3), fields)],
        ):
            with self.subTest(wrong=wrong):
                self.assertFalse(journey.official_passage(wrong))

        second = [dict(item, path=(5, *item['path'][1:])) for item in inventory]
        self.assertTrue(journey.official_passage([*inventory, *second], count=2))
        self.assertFalse(journey.official_passage([*inventory, *second], count=1))

    def test_the_two_namesakes_keep_their_own_assessment_even_when_values_match_across_rows(self):
        def company(path, name, url, rating):
            return [row(path, 'list item'), row((*path, 0), 'text', name),
                    row((*path, 1), 'paragraph', url), row((*path, 2), 'paragraph', rating)]

        original = company((1, 1), 'Alder Works · /works', journey.ORIGINAL_URL, 'Attention balance +3')
        peer = company((2, 2), 'Alder Works · /works', journey.PEER_URL, 'Unassessed')
        all_rows = [*original, *peer]
        self.assertTrue(journey.comparison_rows(all_rows))
        crossed = [*original[:-1], dict(original[-1], name='Unassessed'),
                   *peer[:-1], dict(peer[-1], name='Attention balance +3')]
        self.assertFalse(journey.comparison_rows(crossed))
        self.assertFalse(journey.comparison_rows([*all_rows, *company((2, 3), 'Another name', journey.PEER_URL, 'Unassessed')]))

    def test_first_review_keeps_the_assessment_and_two_unassessed_comparison_rows_separate(self):
        preview = (1,)
        proposed = (*preview, 5)
        body = (*proposed, 1)
        totals = (*body, 1)
        questions = (*body, 2)
        comparison = (*preview, 6)
        namesakes = (*comparison, 3)
        balance = row((*totals, 0), 'paragraph', 'Unassessed')
        namesake_balances = [row((*namesakes, index, 2), 'paragraph', 'Unassessed') for index in range(2)]
        inventory = [
            row(preview, 'section', journey.REVIEW), row((*preview, 0), 'heading', journey.REVIEW),
            row((*preview, 1), 'paragraph', journey.FIRST_SAVE_NOTICE),
            row((*preview, 2), 'paragraph', journey.SCOPE_WARNING),
            row((*preview, 3), 'heading', journey.PROPOSED_PRIORITIES),
            row((*preview, 4), 'list', journey.PROPOSED_PRIORITIES),
            row((*preview, 4, 0), 'list item'),
            row((*preview, 4, 0, 0), 'paragraph', f'{journey.GENERAL} · General · Essential to investigate'),
            row((*preview, 4, 1), 'list item'),
            row((*preview, 4, 1, 0), 'paragraph', f'{journey.TEAM} · {journey.TEAM_LABEL} · Important'),
            row(proposed, 'section', journey.PROPOSED_ASSESSMENT),
            row((*proposed, 0), 'heading', journey.PROPOSED_ASSESSMENT),
            row(body, 'section'),
            row((*body, 0), 'paragraph', 'Priority revision 1 · Evidence revision 0'),
            row(totals, 'section'), balance, row((*totals, 1), 'description list'),
            *facts((*totals, 1), zip(journey.COMPONENTS, ('0', '0', '0', '5'), strict=True)),
            row(questions, 'list'),
            row((*questions, 0), 'list item'),
            row((*questions, 0, 0), 'heading', journey.GENERAL),
            row((*questions, 0, 1), 'paragraph', 'General · Essential to investigate · Unknown'),
            row((*questions, 0, 2), 'paragraph', f'Question: What do we know about {journey.GENERAL}?'),
            row((*questions, 1), 'list item'),
            row((*questions, 1, 0), 'heading', journey.TEAM),
            row((*questions, 1, 1), 'paragraph', f'{journey.TEAM_LABEL} · Important · Unknown'),
            row((*questions, 1, 2), 'paragraph', f'Question: What do we know about {journey.TEAM}?'),
            row(comparison, 'section'),
            row((*comparison, 0), 'paragraph', '2 followed companies · 0 of 2 assessed'),
            row((*comparison, 1), 'paragraph',
                'Assessed companies appear by highest attention balance first. Ties keep their saved order.'),
            row((*comparison, 2), 'heading', 'Unassessed companies'), row(namesakes, 'list'),
        ]
        for index, authority in enumerate((journey.ORIGINAL_URL, journey.PEER_URL)):
            item = (*namesakes, index)
            inventory.extend((row(item, 'list item'), row((*item, 0), 'text', 'Alder Works · /works'),
                              row((*item, 1), 'paragraph', authority), namesake_balances[index]))
        self.assertTrue(journey.criteria_review(inventory))
        self.assert_first_review(inventory)
        for changed in (
            [dict(item, text='Attention balance +3') if item is balance else item for item in inventory],
            [dict(item, text='Attention balance +3') if item is namesake_balances[0] else item for item in inventory],
            [dict(item, text='Attention balance +3') if item is namesake_balances[1] else item for item in inventory],
            [item for item in inventory if item is not balance],
            [*inventory, row((*totals, 3), 'paragraph', 'Unassessed')],
            [item for item in inventory if item is not namesake_balances[1]],
            [dict(item, name=journey.ORIGINAL_URL) if item['name'] == journey.PEER_URL else item for item in inventory],
            [dict(item, path=(*preview, 6, 2)) if item is namesake_balances[1] else item for item in inventory],
        ):
            with self.subTest(changed=changed):
                self.assertFalse(journey.criteria_review(changed))

    def assert_first_review(self, inventory):
        panel_path = (0, 0)
        panel = row(panel_path, 'landmark', journey.PRIORITIES)
        projection = [dict(item, path=(*panel_path, 3, *item['path'][1:])) for item in inventory]
        owner = (*panel_path, 3)
        projection[0]['name'] = journey.REVIEW
        save = row((*owner, 12, 0), 'push button', 'Save reviewed change',
                   states=journey.draft.ENABLED | {'SHOWING'})
        projection.append(save)
        projection.append(row((*owner, 1), 'paragraph',
                              journey.draft.GOAL + ' · ' + journey.draft.company_heading(journey.draft.ORIGINAL)))
        # Place context and the warnings in their original heading-first order.
        for item in projection[1:-2]:
            if item['path'][len(owner)] > 0:
                item['path'] = (*owner, item['path'][len(owner)] + 1, *item['path'][len(owner) + 1:])
        ready = row((*panel_path, 1), 'status')
        carrier = row((*ready['path'], 0), 'static', 'The reviewed change is ready.')
        driver = journey.KeyboardJourney(Mock())
        full = [panel, ready, carrier, *projection]

        def observe():
            return driver.see(journey.REVIEW, journey.criteria_review, initial_review=True)

        def run(tree):
            with (patch.object(driver, 'guard', return_value=(panel, tree)),
                  patch.object(journey.draft, 'wait', side_effect=lambda _app, inspect, _stage: inspect(tree))):
                return observe()

        self.assertEqual(run(full), projection)
        self.assertEqual(driver.review_status, (ready['path'], ready['identity']))
        driver.app.key.assert_not_called()
        driver.first_review = None
        driver.review_status = None
        cases = {
            'owner': [item for item in full if item is not projection[-1]],
            'ready-state': [item for item in full if item is not carrier],
            'first-save-notice': [item for item in full if item['name'] != journey.FIRST_SAVE_NOTICE],
            'scope-warning': [item for item in full if item['name'] != journey.SCOPE_WARNING],
            'summary-group': [item for item in full if not
                              (item['role'] == 'list' and item['name'] == journey.PROPOSED_PRIORITIES)],
            'assessment-group': [item for item in full if not
                                 (item['role'] == 'section' and item['name'] == journey.PROPOSED_ASSESSMENT)],
            'question-items': [item for item in full if item['name'] != f'Question: What do we know about {journey.GENERAL}?'],
            'question-scope': [dict(item, name='General · Important · Unknown')
                               if item['name'] == 'General · Essential to investigate · Unknown' else item
                               for item in full],
            'totals': [dict(item, name='4') if item['role'] == 'description value' and item['name'] == '5'
                       else item for item in full],
            'comparison': [dict(item, name=journey.ORIGINAL_URL) if item['name'] == journey.PEER_URL
                           else item for item in full],
        }
        for detail, tree in cases.items():
            with self.subTest(detail=detail), self.assertRaises(journey.CheckFailure) as failure:
                run(tree)
            self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-' + detail)
        duplicate = row((*panel_path, 4), 'section', journey.REVIEW)
        with self.assertRaises(journey.CheckFailure) as failure:
            run(full + [duplicate])
        self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-owner')
        with patch.object(journey.draft, 'wait', side_effect=journey.CheckFailure('company-draft-control')), \
                self.assertRaises(journey.CheckFailure) as failure:
            observe()
        self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-acquisition')
        warning = next(item for item in full if item['name'] == journey.FIRST_SAVE_NOTICE)
        echo = row((*warning['path'], 0), 'static', journey.FIRST_SAVE_NOTICE)
        self.assertEqual(run(full + [echo]), projection + [echo])
        summary = next(item for item in projection if item['role'] == 'paragraph'
                       and item['name'] == f'{journey.GENERAL} · General · Essential to investigate')
        summary_echo = row((*summary['path'], 0), 'static', summary['name'])
        self.assertEqual(run(full + [echo, summary_echo]), projection + [echo, summary_echo])
        leaf_only = [dict(item, name='') if item is summary else item for item in full]
        self.assertTrue(run(leaf_only + [summary_echo]))
        prompt = next(item for item in projection
                      if item['name'] == f'Question: What do we know about {journey.GENERAL}?')
        prompt_echo = row((*prompt['path'], 0), 'static', prompt['name'])
        self.assertTrue(run(full + [prompt_echo]))
        for owner_row, true_child, detail in ((warning, echo, 'first-save-notice'),
                                              (summary, summary_echo, 'summary-wording'),
                                              (prompt, prompt_echo, 'question-wording')):
            conflicting = row((*owner_row['path'], 0), 'static', 'Contradictory projection')
            duplicate_child = dict(true_child, path=(*owner_row['path'], 1), identity=object())
            for children in ([conflicting], [true_child, duplicate_child]):
                with self.subTest(detail=detail, count=len(children)):
                    with self.assertRaises(journey.CheckFailure) as failure:
                        run(full + children)
                    self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-' + detail)

        peer_summary = next(item for item in projection
                            if item['name'] == f'{journey.TEAM} · {journey.TEAM_LABEL} · Important')
        for detail, changed in (
            ('summary-wording', [dict(item, name=peer_summary['name']) if item is summary
                                 else dict(item, name=summary['name']) if item is peer_summary else item
                                 for item in full]),
            ('summary-wording', [dict(item, path=(*owner, 11)) if item is summary else item
                                 for item in full]),
            ('summary-items', [*full, row((*summary['path'][:-2], 2), 'list item')]),
        ):
            with self.subTest(detail=detail), self.assertRaises(journey.CheckFailure) as failure:
                run(changed)
            self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-' + detail)

        def activate(tree, acquired):
            with (patch.object(driver, 'acquire', return_value=acquired), patch.object(driver, 'focused'),
                  patch.object(driver, 'guard', return_value=(panel, tree)),
                  patch.object(journey.draft, 'snapshot', return_value=tree)):
                driver.press('Save reviewed change', section=journey.REVIEW, prove=journey.criteria_review)

        duplicate_totals = (*owner, 10)
        duplicate_questions = (*owner, 11)
        competitors = (
            ('totals', [
                row(duplicate_totals, 'section'),
                row((*duplicate_totals, 0), 'paragraph', 'Attention balance +3'),
                row((*duplicate_totals, 1), 'description list'),
                *facts((*duplicate_totals, 1),
                       zip(journey.COMPONENTS, ('3', '0', '0', '2'), strict=True)),
            ]),
            *(
                ('question-wording', [
                    row(duplicate_questions, 'list'),
                    row((*duplicate_questions, 0), 'list item'),
                    row((*duplicate_questions, 0, 0), 'heading', criterion),
                ])
                for criterion in (journey.GENERAL, journey.TEAM)
            ),
        )
        for detail, competitor in competitors:
            with self.subTest(duplicate=detail):
                with self.assertRaises(journey.CheckFailure) as failure:
                    run(full + competitor)
                self.assertEqual(failure.exception.reason, journey.CRITERIA_CONTROL + '-review-' + detail)
                run(full)
                with self.assertRaises(journey.CheckFailure):
                    activate(full + competitor, save)
                driver.app.key.assert_not_called()

        run(full)
        driver.app.key.assert_not_called()
        summary_group = next(item for item in projection
                             if item['name'] == journey.PROPOSED_PRIORITIES and item['role'] == 'list')
        assessment_heading = next(item for item in projection
                                  if item['name'] == journey.PROPOSED_ASSESSMENT and item['role'] == 'heading')
        summary_item = next(item for item in projection if item['path'] == summary['path'][:-1])
        for old in (projection[0], save, summary_group, assessment_heading, summary_item, prompt):
            replaced = dict(old, identity=object())
            tree = [replaced if item is old else item for item in full]
            # With a replaced Save, acquisition and the final snapshot agree on the replacement.
            with self.assertRaises(journey.CheckFailure):
                activate(tree, replaced if old is save else save)
            driver.app.key.assert_not_called()
        activate(full, save)
        driver.app.key.assert_called_once_with('Return')

    def test_review_requires_the_pending_status_on_its_original_panel_before_save(self):
        panel = row((0, 0), 'landmark', journey.PRIORITIES)
        preview = row((0, 0, 3), 'section')
        title = row((0, 0, 3, 0), 'heading', journey.REVIEW)
        save = row((0, 0, 3, 1), 'push button', 'Save reviewed change',
                   states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE', 'FOCUSED'})
        pending = row((0, 0, 2), 'status', 'The reviewed change is ready.')
        ready = [panel, pending, preview, title, save]
        branch = [preview, title, save]
        self.assertTrue(journey.review_pending(panel, ready, branch))
        premature = [panel, dict(pending, name='Change saved.'), preview, title, save]
        echo = [panel, preview, title, save, dict(pending, path=(*preview['path'], 2))]
        self.assertFalse(journey.review_pending(panel, premature, branch))
        self.assertFalse(journey.review_pending(panel, echo, echo[1:]))
        self.assertFalse(journey.review_pending(panel, ready + [row((0, 0, 4), 'status', 'Change saved.')], branch))

        app = Mock()
        driver = journey.KeyboardJourney(app)
        with patch.object(driver, 'acquire', return_value=save), \
                patch.object(driver, 'guard', return_value=(panel, premature)), \
                patch.object(journey.draft, 'snapshot', return_value=premature), \
                patch.object(journey.draft, 'keyboard'), self.assertRaises(journey.CheckFailure):
            driver.press('Save reviewed change', section=journey.REVIEW, prove=lambda _: True)
        app.key.assert_not_called()

    def test_button_activation_checks_the_same_native_target_and_single_focused_control(self):
        root = row((0, 0), 'landmark', journey.PRIORITIES)
        target = row((0, 0, 1), 'push button', 'Save reviewed change',
                     states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE', 'FOCUSED'})
        before = (root, [root, target])
        app = Mock()
        driver = journey.KeyboardJourney(app)
        with patch.object(driver, 'acquire', return_value=target),                 patch.object(driver, 'guard', return_value=before),                 patch.object(journey.draft, 'snapshot', return_value=[root, target]),                 patch.object(journey.draft, 'keyboard'):
            driver.press('Save reviewed change')
        self.assertEqual(app.key.call_args_list, [call('Return')])
        app.reset_mock()
        replaced = dict(target, identity=object())
        with patch.object(driver, 'acquire', return_value=target),                 patch.object(driver, 'guard', return_value=(root, [root, replaced])),                 patch.object(journey.draft, 'snapshot', return_value=[root, replaced]),                 patch.object(journey.draft, 'keyboard'), self.assertRaises(journey.CheckFailure):
            driver.press('Save reviewed change')
        app.key.assert_not_called()


    def test_first_criteria_review_reports_only_the_first_failed_action_and_stops(self):
        details = ('set', 'first-wording', 'first-weight', 'add', 'second-wording',
                   'second-scope', 'team-name', 'second-weight', 'submit', 'review-arrival')
        labels = ('Set priorities', 'Priority 1 wording', 'Importance 1', 'Add priority',
                  'Priority 2 wording', 'Scope 2', 'Team name 2', 'Importance 2', 'Review changes', journey.REVIEW)
        prefix = 'company-priorities-priority-criteria-reviewed-'

        class Completed(Exception):
            pass

        for failed in (*range(len(details)), None):
            with self.subTest(failed=failed):
                driver = Mock()
                actions, observations = [], []

                def action(name, *args, **kwargs):
                    # The first passive Current read belongs to the prior stage.
                    if name == journey.CURRENT:
                        return None
                    actions.append(name)
                    if failed is not None and len(actions) - 1 == failed:
                        raise journey.CheckFailure('synthetic-private-detail')

                driver.press.side_effect = action
                driver.fill.side_effect = lambda _section, name, *_a, **_kw: action(name)
                driver.fill_first_wording.side_effect = lambda _opener, _text: action('Priority 1 wording')
                driver.choose.side_effect = action
                driver.see.side_effect = action

                def observed(step):
                    observations.append(step)
                    if step == journey.WRITE_STEPS[1]:
                        raise Completed()

                with (patch.object(journey.draft, 'exact_inventory', return_value=nullcontext()),
                      patch.object(journey.draft, 'validate_documents'),
                      patch.object(journey, 'company_ready'),
                      patch.object(journey, 'enter', return_value=(driver, object()))):
                    if failed is None:
                        with self.assertRaises(Completed):
                            journey.write_priorities(Mock(), object(), observed)
                        self.assertEqual(observations, list(journey.WRITE_STEPS[:2]))
                        self.assertEqual(actions, list(labels))
                    else:
                        with self.assertRaises(journey.CheckFailure) as failure:
                            journey.write_priorities(Mock(), object(), observed)
                        self.assertEqual(failure.exception.reason, prefix + details[failed])
                        self.assertEqual(observations, [journey.WRITE_STEPS[0]])
                        self.assertEqual(actions, list(labels[:failed + 1]))
                        self.assertNotIn('Save reviewed change', actions)


if __name__ == '__main__':
    unittest.main()
