import copy
import unittest

from chronology import InvalidEvidence
from test_chronology import evidence
from functools import partial

from wm_chronology import evaluate_wm as evaluate_window

evaluate_wm = partial(evaluate_window, maximum_gap_ns=100)


def fixture():
    direct = evidence()
    base = {k: v for k, v in direct.items() if k not in ('events', 'frames', 'binding')}
    base['history'] = [{'seq': 0, 'start': 2, 'end': 3}, {'seq': 1, 'start': 13, 'end': 14},
                       {'seq': 2, 'start': 24, 'end': 25}, {'seq': 3, 'start': 43, 'end': 44}]
    absent = {'state_start': 11, 'state_end': 12, 'start': 13, 'end': 14,
              'after_start': 15, 'after_end': 16, 'viewable': False, 'after_viewable': False,
              'client': 'ABSENT', 'absence_bound': True, 'class': 'UNKNOWN'}
    root = {'state_start': 22, 'state_end': 23, 'start': 24, 'end': 25,
            'after_start': 26, 'after_end': 27, 'viewable': False, 'after_viewable': False,
            'client': 'private', 'absence_bound': False, 'class': 'UNKNOWN'}
    wrapped = {'state_start': 41, 'state_end': 42, 'start': 43, 'end': 44,
               'after_start': 45, 'after_end': 46, 'viewable': True, 'after_viewable': True,
               'client': 'private', 'absence_bound': False, 'class': 'STATIC'}
    return {'base': base, 'client': 'private', 'frame': 'wm-private',
            'ownership': {'app_xres': True, 'wm_xres': True, 'process_generation': True, 'same_display': True},
            'events': [{'kind': 'CREATE', 'at': 20, 'window': 'private', 'parent': 'ROOT'},
                       {'kind': 'CREATE', 'at': 21, 'window': 'wm-private', 'parent': 'ROOT'},
                       {'kind': 'CONFIGURE', 'at': 22, 'window': 'private', 'parent': 'ROOT'},
                       {'kind': 'REPARENT', 'at': 30, 'window': 'private', 'parent': 'wm-private'},
                       {'kind': 'CONFIGURE', 'at': 31, 'window': 'private', 'parent': 'wm-private'},
                       {'kind': 'MAP', 'at': 39, 'window': 'private', 'parent': 'wm-private'},
                       {'kind': 'MAP', 'at': 40, 'window': 'wm-private', 'parent': 'ROOT'}],
            'frames': [{'sample': absent, 'parent_before': 'ABSENT', 'parent_after': 'ABSENT'},
                       {'sample': root, 'parent_before': 'ROOT', 'parent_after': 'ROOT'},
                       {'sample': wrapped, 'parent_before': 'wm-private', 'parent_after': 'wm-private'}]}


class WMChronologyTests(unittest.TestCase):
    def test_bound_wrapped_window(self):
        self.assertEqual(evaluate_wm(fixture())['result'], 'SAMPLED')

    def test_foreign_wm_or_replaced_frame_withholds(self):
        value = fixture(); value['ownership']['wm_xres'] = False
        self.assertEqual(evaluate_wm(value)['reason'], 'OWNERSHIP_OR_SCOPE_UNKNOWN')
        value = fixture(); value['frames'][2]['parent_after'] = 'foreign'
        self.assertEqual(evaluate_wm(value)['reason'], 'PARENT_CHAIN_UNKNOWN')

    def test_reparent_after_map_is_not_accepted(self):
        value = fixture(); value['events'].append({'kind': 'REPARENT', 'at': 47, 'window': 'private', 'parent': 'wm-private'})
        with self.assertRaises(InvalidEvidence): evaluate_wm(value)

    def test_initial_unknown_parent_is_not_discarded(self):
        value = fixture(); value['frames'][0]['sample']['absence_bound'] = False
        self.assertEqual(evaluate_wm(value)['reason'], 'PRECREATE_ABSENCE_UNKNOWN')

    def test_precreate_future_client_or_root_parent_is_never_invented(self):
        value = fixture(); value['frames'][0]['sample']['client'] = 'private'
        self.assertEqual(evaluate_wm(value)['reason'], 'PRECREATE_ABSENCE_UNKNOWN')
        value = fixture(); value['frames'][0]['parent_before'] = 'ROOT'
        self.assertEqual(evaluate_wm(value)['reason'], 'PARENT_CHAIN_UNKNOWN')

    def test_client_creation_during_observation_withholds(self):
        value = fixture(); value['events'][0]['at'] = 15
        self.assertEqual(evaluate_wm(value)['reason'], 'CLIENT_CREATION_AMBIGUOUS')

    def test_missing_map_and_lost_event_withhold(self):
        value = fixture(); value['events'].pop()
        self.assertEqual(evaluate_wm(value)['reason'], 'OWNED_MAP_UNAVAILABLE')
        value = fixture(); value['base']['event_loss'] = True
        self.assertEqual(evaluate_wm(value)['reason'], 'COVERAGE_LOST')

    def test_prelaunch_absence_and_impossible_future_frame(self):
        self.assertEqual(evaluate_wm(fixture())['result'], 'SAMPLED')
        value = fixture(); value['base']['prelaunch_scopes'][0]['parent_after'] = 'wm-private'
        self.assertEqual(evaluate_wm(value)['reason'], 'PRELAUNCH_PARENT_UNKNOWN')

    def test_reparent_crossing_a_capture_is_unknown(self):
        value = fixture(); value['events'][3]['at'] = 26
        self.assertEqual(evaluate_wm(value)['reason'], 'PARENT_CHAIN_UNKNOWN')

    def test_map_straddle_and_overrun(self):
        value = fixture(); value['frames'][2]['sample']['state_start'] = 39
        self.assertEqual(evaluate_wm(value)['reason'], 'MAP_OR_VIEWABILITY_AMBIGUOUS')
        value = fixture(); value['base']['frame_overrun'] = True
        self.assertEqual(evaluate_wm(value)['reason'], 'COVERAGE_LOST')


if __name__ == '__main__':
    unittest.main()
