import copy
import unittest

from functools import partial

from chronology import InvalidEvidence, evaluate as evaluate_samples

evaluate = partial(evaluate_samples, maximum_gap_ns=100)


def evidence():
    return {'armed': 1, 'launch': 10, 'capture_end': 100, 'event_loss': False,
            'frame_overrun': False, 'binding': True, 'geometry_stable': True,
            'source_complete': True,
            'history': [{'seq': 0, 'start': 2, 'end': 3}, {'seq': 1, 'start': 17, 'end': 18},
                        {'seq': 2, 'start': 33, 'end': 34}],
            'prelaunch_scopes': [{'before_start': 1, 'before_end': 2, 'after_start': 4, 'after_end': 5,
                                  'parent_before': 'ABSENT', 'parent_after': 'ABSENT'}],
            'events': [{'kind': 'CREATE', 'at': 12, 'client': 'private'},
                       {'kind': 'MAP', 'at': 30, 'client': 'private'}],
            'frames': [{'state_start': 15, 'state_end': 16, 'start': 17, 'end': 18,
                        'after_start': 19, 'after_end': 20, 'viewable': False,
                        'after_viewable': False, 'client': 'private', 'absence_bound': False, 'class': 'UNKNOWN'},
                       {'state_start': 31, 'state_end': 32, 'start': 33, 'end': 34,
                        'after_start': 35, 'after_end': 36, 'viewable': True,
                        'after_viewable': True, 'client': 'private', 'absence_bound': False, 'class': 'STATIC'}]}


class ChronologyTests(unittest.TestCase):
    def test_timed_map_and_viewable_reply_before_capture(self):
        self.assertEqual(evaluate(evidence()), {'result': 'SAMPLED', 'reason': 'ABSOLUTE_FIRST_UNMEASURED',
                                                'firstSample': 'STATIC', 'maxStartGapNs': 16, 'maxObservationGapNs': 17})

    def test_straddling_scope_does_not_become_post_map(self):
        value = evidence(); value['frames'][1]['state_start'] = 29
        self.assertEqual(evaluate(value)['reason'], 'MAP_OR_VIEWABILITY_AMBIGUOUS')

    def test_overrun_never_qualifies(self):
        value = evidence(); value['frame_overrun'] = True
        self.assertEqual(evaluate(value)['reason'], 'COVERAGE_LOST')

    def test_map_may_precede_received_event(self):
        value = evidence(); value['frames'][0]['after_viewable'] = True
        self.assertEqual(evaluate(value)['reason'], 'EARLY_SAMPLE_UNATTRIBUTED')

    def test_earlier_unknown_is_not_discarded(self):
        value = evidence(); value['frames'][1]['class'] = 'UNKNOWN'
        value['frames'].append({'state_start': 37, 'state_end': 38, 'start': 39, 'end': 40,
                                'after_start': 41, 'after_end': 42, 'viewable': True,
                                'after_viewable': True, 'client': 'private', 'absence_bound': False, 'class': 'STATIC'})
        value['history'].append({'seq': 3, 'start': 39, 'end': 40})
        self.assertEqual(evaluate(value)['reason'], 'FIRST_SAMPLE_UNCLASSIFIED')

    def test_nonstatic_sample_is_preserved_without_first_paint_claim(self):
        value = evidence(); value['frames'][1]['class'] = 'ANIMATED'
        self.assertEqual(evaluate(value)['firstSample'], 'ANIMATED')
        self.assertEqual(evaluate(value)['reason'], 'ABSOLUTE_FIRST_UNMEASURED')

    def test_foreign_client_or_invalid_order_rejected(self):
        for mutation in ('foreign', 'order'):
            with self.subTest(mutation=mutation):
                value = evidence()
                if mutation == 'foreign': value['frames'][1]['client'] = 'other'
                else: value['frames'][1]['state_end'] = 34
                with self.assertRaises(InvalidEvidence): evaluate(value)

    def test_topology_change_and_event_loss_withhold(self):
        value = evidence(); value['events'].insert(1, {'kind': 'REPARENT', 'at': 20, 'client': 'private'})
        self.assertEqual(evaluate(value)['reason'], 'WINDOW_TOPOLOGY_CHANGED')
        value = evidence(); value['event_loss'] = True
        self.assertEqual(evaluate(value)['reason'], 'COVERAGE_LOST')

    def test_ownership_unknown_withholds(self):
        value = evidence(); value['binding'] = False
        self.assertEqual(evaluate(value)['reason'], 'OWNERSHIP_OR_SCOPE_UNKNOWN')

    def test_missing_prelaunch_or_omitted_early_frame_withholds(self):
        value = evidence(); value['history'].pop(0)
        for i, row in enumerate(value['history']): row['seq'] = i
        self.assertEqual(evaluate(value)['reason'], 'PRELAUNCH_HISTORY_UNAVAILABLE')
        value = evidence(); value['frames'].pop(0)
        self.assertEqual(evaluate(value)['reason'], 'EARLY_SAMPLE_UNATTRIBUTED')

    def test_future_parent_in_prelaunch_witness_withholds(self):
        value = evidence(); value['prelaunch_scopes'][0]['parent_before'] = 'future-window'
        self.assertEqual(evaluate(value)['reason'], 'PRELAUNCH_PARENT_UNKNOWN')

    def test_early_gap_withholds(self):
        value = evidence(); value['history'][0] = {'seq': 0, 'start': 2, 'end': 3}
        value['launch'] = 30_000_000; value['capture_end'] = 30_000_100
        for event in value['events']: event['at'] += 30_000_000
        for sample in value['frames']:
            for key in ('state_start', 'state_end', 'start', 'end', 'after_start', 'after_end'): sample[key] += 30_000_000
        for row in value['history'][1:]: row['start'] += 30_000_000; row['end'] += 30_000_000
        self.assertEqual(evaluate(value)['reason'], 'CAPTURE_GAP_EXCEEDED')


if __name__ == '__main__':
    unittest.main()
