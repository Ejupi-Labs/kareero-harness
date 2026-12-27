"""Controls for the exact installed company priorities observation."""

import unittest
from contextlib import nullcontext
from unittest.mock import Mock, call, patch

import installed_company_priorities_window as journey


def row(path, role, name='', *, identity=None, text='', states=None, selected=None):
    return {'path': path, 'identity': identity or object(), 'role': role, 'name': name, 'text': text,
            'states': set(states or {'VISIBLE', 'SHOWING'}), 'selected': set(selected or ())}


def facts(path, rows):
    return [row((*path, index), 'description term' if index % 2 == 0 else 'description value', name)
            for index, name in enumerate(value for pair in rows for value in pair)]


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
        totals = (1, 4, 1)
        comparison = (1, 5)
        namesakes = (*comparison, 3)
        balance = row((*totals, 0), 'paragraph', 'Unassessed')
        namesake_balances = [row((*namesakes, index, 2), 'paragraph', 'Unassessed') for index in range(2)]
        inventory = [
            row(preview, 'section'), row((*preview, 0), 'heading', journey.REVIEW),
            row((*preview, 1), 'paragraph', 'Earlier builds cannot open this company shelf after the first save.'),
            row((*preview, 2), 'paragraph', 'These changes affect all followed companies in this goal.'),
            row((*preview, 3), 'list'),
            row((*preview, 3, 0), 'list item', f'{journey.GENERAL} · General · Essential to investigate'),
            row((*preview, 3, 1), 'list item', f'{journey.TEAM} · {journey.TEAM_LABEL} · Important'),
            row((*preview, 4), 'section'), row((*preview, 4, 0), 'paragraph', 'Priority revision 1 · Evidence revision 0'),
            row(totals, 'section'), balance, row((*totals, 1), 'description list'),
            *facts((*totals, 1), zip(journey.COMPONENTS, ('0', '0', '0', '5'), strict=True)),
            row((*preview, 4, 2), 'list'),
            row((*preview, 4, 2, 0), 'list item'),
            row((*preview, 4, 2, 0, 0), 'heading', journey.GENERAL),
            row((*preview, 4, 2, 0, 1), 'paragraph', 'General · Essential to investigate · Unknown'),
            row((*preview, 4, 2, 0, 2), 'paragraph', f'Question: What do we know about {journey.GENERAL}?'),
            row((*preview, 4, 2, 1), 'list item'),
            row((*preview, 4, 2, 1, 0), 'heading', journey.TEAM),
            row((*preview, 4, 2, 1, 1), 'paragraph', f'{journey.TEAM_LABEL} · Important · Unknown'),
            row((*preview, 4, 2, 1, 2), 'paragraph', f'Question: What do we know about {journey.TEAM}?'),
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
